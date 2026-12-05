"""Remote session lifecycle and authorization."""

from __future__ import annotations

import uuid
from datetime import timedelta

from sqlalchemy import func, or_, select
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.errors import ConflictError, ForbiddenError, NotFoundError
from app.core.security import generate_session_code
from app.db.base import utcnow
from app.models import (
    Device,
    DevicePermission,
    RemoteSession,
    SessionParticipant,
    SessionStatus,
    User,
)
from app.schemas import SessionPermissions
from app.schemas.session import SessionOut
from app.services import audit

PENDING_TTL_MINUTES = 5
SESSION_MAX_HOURS = 12


async def _unique_code(db: AsyncSession) -> str:
    for _ in range(25):
        candidate = generate_session_code()
        exists = await db.execute(select(RemoteSession.id).where(RemoteSession.code == candidate))
        if exists.scalar_one_or_none() is None:
            return candidate
    raise ConflictError("Could not allocate a session code", code="session_code_exhausted")


async def _event(
    db: AsyncSession,
    session: RemoteSession,
    event_type: str,
    *,
    actor_device_id: uuid.UUID | None = None,
    actor_user_id: uuid.UUID | None = None,
    data: dict | None = None,
) -> None:
    from app.models import SessionEvent

    db.add(
        SessionEvent(
            session_id=session.id,
            event_type=event_type,
            actor_device_id=actor_device_id,
            actor_user_id=actor_user_id,
            data=data or {},
        )
    )


async def _permission_grant(
    db: AsyncSession, *, host_device_id: uuid.UUID, grantee_user_id: uuid.UUID
) -> DevicePermission | None:
    result = await db.execute(
        select(DevicePermission).where(
            DevicePermission.device_id == host_device_id,
            DevicePermission.grantee_user_id == grantee_user_id,
        )
    )
    grant = result.scalar_one_or_none()
    if grant is None:
        return None
    if grant.expires_at is not None and grant.expires_at < utcnow():
        return None
    return grant


def permissions_from_grant(grant: DevicePermission) -> SessionPermissions:
    return SessionPermissions(
        view=grant.can_view,
        control=grant.can_control,
        file_transfer=grant.can_transfer_files,
        clipboard=grant.can_sync_clipboard,
        audio=False,
    )


async def request_session(
    db: AsyncSession,
    *,
    requester: User,
    controller_device: Device,
    target_uid: str,
    requested_permissions: SessionPermissions | None = None,
    message: str | None = None,
    ip_address: str | None = None,
    user_agent: str | None = None,
) -> RemoteSession:
    host_device = await db.execute(select(Device).where(Device.device_uid == target_uid))
    host = host_device.scalar_one_or_none()
    if host is None:
        raise NotFoundError("Target device not found", code="device_not_found")
    if host.is_revoked:
        raise ConflictError("Target device is revoked", code="device_revoked")
    if host.id == controller_device.id:
        raise ConflictError("Cannot start a session with the same device", code="same_device")

    requested = requested_permissions or SessionPermissions()
    grant = await _permission_grant(
        db, host_device_id=host.id, grantee_user_id=requester.id
    )
    auto_accept = bool(host.unattended_enabled and grant is not None)

    session = RemoteSession(
        code=await _unique_code(db),
        host_device_id=host.id,
        controller_device_id=controller_device.id,
        requested_by_user_id=requester.id,
        status=SessionStatus.ACCEPTED.value if auto_accept else SessionStatus.PENDING.value,
        permissions=(
            permissions_from_grant(grant).model_dump() if auto_accept and grant else requested.model_dump()
        ),
        requested_at=utcnow(),
        accepted_at=utcnow() if auto_accept else None,
        expires_at=utcnow()
        + timedelta(
            minutes=PENDING_TTL_MINUTES if not auto_accept else SESSION_MAX_HOURS * 60
        ),
    )
    db.add(session)
    await db.flush()

    db.add_all(
        [
            SessionParticipant(
                session_id=session.id,
                device_id=host.id,
                user_id=host.owner_id,
                role="host",
            ),
            SessionParticipant(
                session_id=session.id,
                device_id=controller_device.id,
                user_id=requester.id,
                role="controller",
            ),
        ]
    )
    await _event(
        db,
        session,
        "session.requested",
        actor_device_id=controller_device.id,
        actor_user_id=requester.id,
        data={"permissions": session.permissions, "auto_accepted": auto_accept},
    )
    await audit.record(
        db,
        action="session.request",
        actor_user_id=requester.id,
        actor_device_id=controller_device.id,
        target_type="session",
        target_id=str(session.id),
        ip_address=ip_address,
        user_agent=user_agent,
        metadata={
            "host_device_uid": host.device_uid,
            "auto_accepted": auto_accept,
            "code": session.code,
        },
    )
    await db.flush()
    return session


async def get_session(db: AsyncSession, session_id: uuid.UUID) -> RemoteSession:
    session = await db.get(RemoteSession, session_id)
    if session is None:
        raise NotFoundError("Session not found", code="session_not_found")
    return session


async def is_participant_user(db: AsyncSession, session: RemoteSession, user: User) -> bool:
    if session.requested_by_user_id == user.id:
        return True
    host = await db.get(Device, session.host_device_id)
    return bool(host and host.owner_id == user.id)


async def get_session_for_user(
    db: AsyncSession, *, session_id: uuid.UUID, user: User
) -> RemoteSession:
    session = await get_session(db, session_id)
    if not await is_participant_user(db, session, user):
        raise ForbiddenError("You are not a participant in this session")
    return session


async def get_session_for_device(
    db: AsyncSession, *, session_id: uuid.UUID, device: Device
) -> RemoteSession:
    session = await get_session(db, session_id)
    if device.id not in (session.host_device_id, session.controller_device_id):
        raise ForbiddenError("This device is not a participant in the session")
    return session


def _is_terminal(session: RemoteSession) -> bool:
    return session.status in {
        SessionStatus.REJECTED.value,
        SessionStatus.TERMINATED.value,
        SessionStatus.EXPIRED.value,
    }


async def accept_session(
    db: AsyncSession,
    *,
    session: RemoteSession,
    permissions: SessionPermissions | None,
    actor_device_id: uuid.UUID | None = None,
    actor_user_id: uuid.UUID | None = None,
    ip_address: str | None = None,
    user_agent: str | None = None,
) -> RemoteSession:
    if session.status != SessionStatus.PENDING.value:
        raise ConflictError("Session is not pending", code="invalid_state")
    session.status = SessionStatus.ACCEPTED.value
    session.accepted_at = utcnow()
    if permissions is not None:
        session.permissions = permissions.model_dump()
    session.expires_at = utcnow() + timedelta(hours=SESSION_MAX_HOURS)
    await _event(
        db,
        session,
        "session.accepted",
        actor_device_id=actor_device_id,
        actor_user_id=actor_user_id,
        data={"permissions": session.permissions},
    )
    await audit.record(
        db,
        action="session.accept",
        actor_user_id=actor_user_id,
        actor_device_id=actor_device_id,
        target_type="session",
        target_id=str(session.id),
        ip_address=ip_address,
        user_agent=user_agent,
    )
    await db.flush()
    return session


async def reject_session(
    db: AsyncSession,
    *,
    session: RemoteSession,
    reason: str,
    actor_device_id: uuid.UUID | None = None,
    actor_user_id: uuid.UUID | None = None,
    ip_address: str | None = None,
    user_agent: str | None = None,
) -> RemoteSession:
    if session.status != SessionStatus.PENDING.value:
        raise ConflictError("Session is not pending", code="invalid_state")
    session.status = SessionStatus.REJECTED.value
    session.ended_at = utcnow()
    session.ended_reason = reason
    await _event(
        db,
        session,
        "session.rejected",
        actor_device_id=actor_device_id,
        actor_user_id=actor_user_id,
        data={"reason": reason},
    )
    await audit.record(
        db,
        action="session.reject",
        actor_user_id=actor_user_id,
        actor_device_id=actor_device_id,
        target_type="session",
        target_id=str(session.id),
        ip_address=ip_address,
        user_agent=user_agent,
        metadata={"reason": reason},
    )
    await db.flush()
    return session


async def terminate_session(
    db: AsyncSession,
    *,
    session: RemoteSession,
    reason: str,
    actor_device_id: uuid.UUID | None = None,
    actor_user_id: uuid.UUID | None = None,
    ip_address: str | None = None,
    user_agent: str | None = None,
) -> RemoteSession:
    if _is_terminal(session):
        raise ConflictError("Session already ended", code="invalid_state")
    session.status = SessionStatus.TERMINATED.value
    session.ended_at = utcnow()
    session.ended_reason = reason
    participants = await db.execute(
        select(SessionParticipant).where(SessionParticipant.session_id == session.id)
    )
    for participant in participants.scalars().all():
        if participant.left_at is None:
            participant.left_at = utcnow()
    await _event(
        db,
        session,
        "session.terminated",
        actor_device_id=actor_device_id,
        actor_user_id=actor_user_id,
        data={"reason": reason},
    )
    await audit.record(
        db,
        action="session.terminate",
        actor_user_id=actor_user_id,
        actor_device_id=actor_device_id,
        target_type="session",
        target_id=str(session.id),
        ip_address=ip_address,
        user_agent=user_agent,
        metadata={"reason": reason},
    )
    await db.flush()
    return session


async def mark_active(
    db: AsyncSession, *, session: RemoteSession, device: Device
) -> None:
    if session.status == SessionStatus.ACCEPTED.value:
        session.status = SessionStatus.ACTIVE.value
        session.started_at = session.started_at or utcnow()
        await _event(
            db,
            session,
            "session.active",
            actor_device_id=device.id,
            actor_user_id=device.owner_id,
        )
        await db.flush()


async def history(
    db: AsyncSession,
    *,
    user: User,
    limit: int = 20,
    offset: int = 0,
) -> tuple[list[RemoteSession], int]:
    owned_device_ids = select(Device.id).where(Device.owner_id == user.id)
    condition = or_(
        RemoteSession.requested_by_user_id == user.id,
        RemoteSession.host_device_id.in_(owned_device_ids),
    )
    total = await db.scalar(select(func.count()).select_from(RemoteSession).where(condition))
    result = await db.execute(
        select(RemoteSession)
        .where(condition)
        .order_by(RemoteSession.requested_at.desc())
        .limit(limit)
        .offset(offset)
    )
    return list(result.scalars().all()), int(total or 0)


async def to_out(db: AsyncSession, session: RemoteSession) -> SessionOut:
    host = await db.get(Device, session.host_device_id)
    controller = await db.get(Device, session.controller_device_id)
    requester = await db.get(User, session.requested_by_user_id)
    return SessionOut(
        id=session.id,
        code=session.code,
        status=session.status,
        permissions=session.permissions or {},
        host_device_uid=host.device_uid if host else None,
        controller_device_uid=controller.device_uid if controller else None,
        requester_name=requester.full_name if requester else None,
        target_name=host.name if host else None,
        requested_at=session.requested_at,
        accepted_at=session.accepted_at,
        started_at=session.started_at,
        ended_at=session.ended_at,
        ended_reason=session.ended_reason,
        expires_at=session.expires_at,
    )

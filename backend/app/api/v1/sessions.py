"""Session lifecycle REST endpoints."""

from __future__ import annotations

import uuid

from fastapi import APIRouter, Query, Request
from sqlalchemy import select

from app.api.deps import (
    CurrentUser,
    DbSession,
    authenticate_device_token,
    request_context,
)
from app.core.errors import ConflictError, ForbiddenError
from app.models import Device, SessionEvent
from app.realtime.manager import manager
from app.schemas.session import (
    SessionAcceptRequest,
    SessionEventOut,
    SessionHistory,
    SessionOut,
    SessionRejectRequest,
    SessionRequest,
    SessionTerminateRequest,
)
from app.services import session_service

router = APIRouter(prefix="/sessions", tags=["sessions"])


async def _resolve_controller_device(
    db: DbSession, user: CurrentUser, request: Request
) -> Device:
    token = request.headers.get("x-device-token")
    if token:
        device = await authenticate_device_token(db, token)
        if device.owner_id != user.id:
            raise ForbiddenError("Device does not belong to the authenticated user")
        return device
    result = await db.execute(
        select(Device)
        .where(Device.owner_id == user.id, Device.is_revoked.is_(False))
        .order_by(Device.created_at.desc())
        .limit(1)
    )
    device = result.scalar_one_or_none()
    if device is None:
        raise ConflictError(
            "Register a device before starting a session", code="no_registered_device"
        )
    return device


async def _notify_host_pending(db: DbSession, session) -> None:
    host = await db.get(Device, session.host_device_id)
    controller = await db.get(Device, session.controller_device_id)
    from app.models import User

    requester = await db.get(User, session.requested_by_user_id)
    if host is None:
        return
    await manager.send(
        host.id,
        {
            "type": "session.request",
            "v": 1,
            "session": {
                "id": str(session.id),
                "code": session.code,
                "requester": {
                    "device_uid": controller.device_uid if controller else None,
                    "name": controller.name if controller else None,
                    "user_name": requester.full_name if requester else None,
                },
                "permissions": session.permissions,
                "requested_at": session.requested_at.isoformat(),
            },
        },
    )


@router.post("/request", response_model=SessionOut)
async def request_session(
    payload: SessionRequest, request: Request, user: CurrentUser, db: DbSession
) -> SessionOut:
    ip, ua = request_context(request)
    controller = await _resolve_controller_device(db, user, request)
    session = await session_service.request_session(
        db,
        requester=user,
        controller_device=controller,
        target_uid=payload.target_device_uid,
        requested_permissions=payload.requested_permissions,
        message=payload.message,
        ip_address=ip,
        user_agent=ua,
    )
    await db.commit()
    if session.status == "pending":
        await _notify_host_pending(db, session)
    elif session.status == "accepted":
        await manager.send(
            controller.id,
            {
                "type": "session.accepted",
                "v": 1,
                "session_id": str(session.id),
                "permissions": session.permissions,
                "peer_device_uid": (await db.get(Device, session.host_device_id)).device_uid,
            },
        )
    return await session_service.to_out(db, session)


@router.get("/history", response_model=SessionHistory)
async def session_history(
    user: CurrentUser,
    db: DbSession,
    limit: int = Query(default=20, ge=1, le=100),
    offset: int = Query(default=0, ge=0),
) -> SessionHistory:
    sessions, total = await session_service.history(db, user=user, limit=limit, offset=offset)
    items = [await session_service.to_out(db, session) for session in sessions]
    return SessionHistory(items=items, total=total, limit=limit, offset=offset)


@router.get("/{session_id}", response_model=SessionOut)
async def get_session(session_id: uuid.UUID, user: CurrentUser, db: DbSession) -> SessionOut:
    session = await session_service.get_session_for_user(db, session_id=session_id, user=user)
    return await session_service.to_out(db, session)


@router.get("/{session_id}/events", response_model=list[SessionEventOut])
async def get_session_events(
    session_id: uuid.UUID, user: CurrentUser, db: DbSession
) -> list[SessionEventOut]:
    await session_service.get_session_for_user(db, session_id=session_id, user=user)
    result = await db.execute(
        select(SessionEvent)
        .where(SessionEvent.session_id == session_id)
        .order_by(SessionEvent.created_at.asc())
    )
    return [SessionEventOut.model_validate(event) for event in result.scalars().all()]


async def _ensure_host_actor(db: DbSession, session, user: CurrentUser, request: Request) -> Device:
    host = await db.get(Device, session.host_device_id)
    if host is None:
        raise ForbiddenError("Host device no longer exists")
    token = request.headers.get("x-device-token")
    if token:
        device = await authenticate_device_token(db, token)
        if device.id != host.id:
            raise ForbiddenError("Only the host device can perform this action")
        return device
    if host.owner_id != user.id:
        raise ForbiddenError("Only the host owner can perform this action")
    return host


@router.post("/{session_id}/accept", response_model=SessionOut)
async def accept_session(
    session_id: uuid.UUID,
    payload: SessionAcceptRequest,
    request: Request,
    user: CurrentUser,
    db: DbSession,
) -> SessionOut:
    ip, ua = request_context(request)
    session = await session_service.get_session_for_user(db, session_id=session_id, user=user)
    host = await _ensure_host_actor(db, session, user, request)
    session = await session_service.accept_session(
        db,
        session=session,
        permissions=payload.permissions,
        actor_device_id=host.id,
        actor_user_id=user.id,
        ip_address=ip,
        user_agent=ua,
    )
    await db.commit()
    await _notify_acceptance(db, session)
    return await session_service.to_out(db, session)


async def _notify_acceptance(db: DbSession, session) -> None:
    host = await db.get(Device, session.host_device_id)
    controller = await db.get(Device, session.controller_device_id)
    payload_host = {
        "type": "session.accepted",
        "v": 1,
        "session_id": str(session.id),
        "permissions": session.permissions,
        "peer_device_uid": controller.device_uid if controller else None,
        "expires_at": session.expires_at.isoformat() if session.expires_at else None,
    }
    payload_controller = {
        "type": "session.accepted",
        "v": 1,
        "session_id": str(session.id),
        "permissions": session.permissions,
        "peer_device_uid": host.device_uid if host else None,
        "expires_at": session.expires_at.isoformat() if session.expires_at else None,
    }
    if host:
        await manager.send(host.id, payload_host)
    if controller:
        await manager.send(controller.id, payload_controller)


@router.post("/{session_id}/reject", response_model=SessionOut)
async def reject_session(
    session_id: uuid.UUID,
    payload: SessionRejectRequest,
    request: Request,
    user: CurrentUser,
    db: DbSession,
) -> SessionOut:
    ip, ua = request_context(request)
    session = await session_service.get_session_for_user(db, session_id=session_id, user=user)
    host = await _ensure_host_actor(db, session, user, request)
    session = await session_service.reject_session(
        db,
        session=session,
        reason=payload.reason,
        actor_device_id=host.id,
        actor_user_id=user.id,
        ip_address=ip,
        user_agent=ua,
    )
    await db.commit()
    controller = await db.get(Device, session.controller_device_id)
    if controller:
        await manager.send(
            controller.id,
            {
                "type": "session.rejected",
                "v": 1,
                "session_id": str(session.id),
                "reason": payload.reason,
            },
        )
    return await session_service.to_out(db, session)


@router.post("/{session_id}/terminate", response_model=SessionOut)
async def terminate_session(
    session_id: uuid.UUID,
    payload: SessionTerminateRequest,
    request: Request,
    user: CurrentUser,
    db: DbSession,
) -> SessionOut:
    ip, ua = request_context(request)
    session = await session_service.get_session_for_user(db, session_id=session_id, user=user)
    token = request.headers.get("x-device-token")
    actor_device_id = None
    if token:
        device = await authenticate_device_token(db, token)
        if device.id not in (session.host_device_id, session.controller_device_id):
            raise ForbiddenError("Device is not a session participant")
        actor_device_id = device.id
    session = await session_service.terminate_session(
        db,
        session=session,
        reason=payload.reason,
        actor_device_id=actor_device_id,
        actor_user_id=user.id,
        ip_address=ip,
        user_agent=ua,
    )
    await db.commit()
    for device_id in (session.host_device_id, session.controller_device_id):
        if device_id == actor_device_id:
            continue
        await manager.send(
            device_id,
            {
                "type": "session.terminated",
                "v": 1,
                "session_id": str(session.id),
                "reason": payload.reason,
            },
        )
    return await session_service.to_out(db, session)


__all__ = ["router"]

"""Administration read APIs (superuser only)."""

from __future__ import annotations

import uuid
from datetime import timedelta

from fastapi import APIRouter, Query
from sqlalchemy import func, select

from app.api.deps import DbSession, PresenceDep, SuperUser
from app.core.errors import NotFoundError
from app.db.base import utcnow
from app.models import Device, RemoteSession, SessionStatus, User
from app.schemas.admin import (
    AdminDeviceOut,
    AdminSessionOut,
    AdminUserOut,
    AdminUserUpdate,
    OverviewOut,
)
from app.services import audit as audit_service

router = APIRouter(prefix="/admin", tags=["admin"])


@router.get("/overview", response_model=OverviewOut)
async def overview(
    admin: SuperUser, db: DbSession, presence: PresenceDep
) -> OverviewOut:
    since = utcnow() - timedelta(hours=24)
    users = await db.scalar(select(func.count()).select_from(User)) or 0
    devices = await db.scalar(select(func.count()).select_from(Device)) or 0
    active = (
        await db.scalar(
            select(func.count())
            .select_from(RemoteSession)
            .where(
                RemoteSession.status.in_(
                    [SessionStatus.ACCEPTED.value, SessionStatus.ACTIVE.value]
                )
            )
        )
        or 0
    )
    pending = (
        await db.scalar(
            select(func.count())
            .select_from(RemoteSession)
            .where(RemoteSession.status == SessionStatus.PENDING.value)
        )
        or 0
    )
    last_24h = (
        await db.scalar(
            select(func.count())
            .select_from(RemoteSession)
            .where(RemoteSession.requested_at >= since)
        )
        or 0
    )
    online = len(await presence.online_ids())
    return OverviewOut(
        users=int(users),
        devices=int(devices),
        online_devices=online,
        active_sessions=int(active),
        pending_sessions=int(pending),
        sessions_last_24h=int(last_24h),
    )


@router.get("/users", response_model=list[AdminUserOut])
async def list_users(
    admin: SuperUser,
    db: DbSession,
    limit: int = Query(default=50, ge=1, le=200),
    offset: int = Query(default=0, ge=0),
) -> list[AdminUserOut]:
    result = await db.execute(
        select(User).order_by(User.created_at.desc()).limit(limit).offset(offset)
    )
    return [AdminUserOut.model_validate(user) for user in result.scalars().all()]


@router.patch("/users/{user_id}", response_model=AdminUserOut)
async def update_user(
    user_id: uuid.UUID,
    payload: AdminUserUpdate,
    admin: SuperUser,
    db: DbSession,
) -> AdminUserOut:
    user = await db.get(User, user_id)
    if user is None:
        raise NotFoundError("User not found")
    if payload.is_active is not None:
        user.is_active = payload.is_active
    if payload.is_superuser is not None:
        user.is_superuser = payload.is_superuser
    await audit_service.record(
        db,
        action="admin.user_update",
        actor_user_id=admin.id,
        target_type="user",
        target_id=str(user.id),
        metadata=payload.model_dump(exclude_none=True),
    )
    await db.flush()
    return AdminUserOut.model_validate(user)


@router.get("/devices", response_model=list[AdminDeviceOut])
async def list_devices(
    admin: SuperUser,
    db: DbSession,
    presence: PresenceDep,
    limit: int = Query(default=50, ge=1, le=200),
    offset: int = Query(default=0, ge=0),
) -> list[AdminDeviceOut]:
    result = await db.execute(
        select(Device).order_by(Device.created_at.desc()).limit(limit).offset(offset)
    )
    online_ids = await presence.online_ids()
    items: list[AdminDeviceOut] = []
    for device in result.scalars().all():
        item = AdminDeviceOut.model_validate(device)
        item.online = device.id in online_ids
        items.append(item)
    return items


@router.get("/sessions", response_model=list[AdminSessionOut])
async def list_sessions(
    admin: SuperUser,
    db: DbSession,
    limit: int = Query(default=50, ge=1, le=200),
    offset: int = Query(default=0, ge=0),
) -> list[AdminSessionOut]:
    result = await db.execute(
        select(RemoteSession)
        .order_by(RemoteSession.requested_at.desc())
        .limit(limit)
        .offset(offset)
    )
    return [AdminSessionOut.model_validate(session) for session in result.scalars().all()]

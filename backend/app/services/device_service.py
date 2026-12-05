"""Device registration, ownership and revocation."""

from __future__ import annotations

import uuid

from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.errors import ConflictError, ForbiddenError, NotFoundError
from app.core.security import generate_device_token, generate_device_uid, sha256_hex
from app.db.base import utcnow
from app.models import Device, DeviceCredential, User
from app.schemas.device import DeviceRegisterRequest
from app.services import audit


async def _unique_device_uid(db: AsyncSession) -> str:
    for _ in range(25):
        candidate = generate_device_uid()
        exists = await db.execute(select(Device.id).where(Device.device_uid == candidate))
        if exists.scalar_one_or_none() is None:
            return candidate
    raise ConflictError("Could not allocate a device ID, try again", code="device_uid_exhausted")


async def register_device(
    db: AsyncSession,
    *,
    owner: User,
    payload: DeviceRegisterRequest,
    ip_address: str | None = None,
    user_agent: str | None = None,
) -> tuple[Device, str]:
    device_uid = await _unique_device_uid(db)
    raw_token = generate_device_token()
    device = Device(
        owner_id=owner.id,
        organization_id=payload.organization_id,
        device_uid=device_uid,
        name=payload.name,
        platform=payload.platform,
        os_version=payload.os_version,
        app_version=payload.app_version,
        public_key=payload.public_key,
        fingerprint=payload.fingerprint,
    )
    db.add(device)
    await db.flush()
    db.add(
        DeviceCredential(
            device_id=device.id,
            token_hash=sha256_hex(raw_token),
            label="primary",
        )
    )
    await audit.record(
        db,
        action="device.register",
        actor_user_id=owner.id,
        target_type="device",
        target_id=str(device.id),
        ip_address=ip_address,
        user_agent=user_agent,
        metadata={"device_uid": device.device_uid},
    )
    await db.flush()
    return device, raw_token


async def list_owned_devices(db: AsyncSession, owner: User) -> list[Device]:
    result = await db.execute(
        select(Device).where(Device.owner_id == owner.id).order_by(Device.created_at.desc())
    )
    return list(result.scalars().all())


async def get_owned_device(db: AsyncSession, owner: User, device_id: uuid.UUID) -> Device:
    device = await db.get(Device, device_id)
    if device is None:
        raise NotFoundError("Device not found", code="device_not_found")
    if device.owner_id != owner.id:
        raise ForbiddenError("You do not own this device")
    return device


async def get_device_by_uid(db: AsyncSession, device_uid: str) -> Device:
    result = await db.execute(select(Device).where(Device.device_uid == device_uid))
    device = result.scalar_one_or_none()
    if device is None:
        raise NotFoundError("Device not found", code="device_not_found")
    return device


async def update_device(
    db: AsyncSession,
    *,
    device: Device,
    name: str | None = None,
    unattended_enabled: bool | None = None,
    actor: User,
    ip_address: str | None = None,
    user_agent: str | None = None,
) -> Device:
    changed: list[str] = []
    if name is not None and name != device.name:
        device.name = name
        changed.append("name")
    if unattended_enabled is not None and unattended_enabled != device.unattended_enabled:
        device.unattended_enabled = unattended_enabled
        changed.append("unattended_enabled")
    if changed:
        await audit.record(
            db,
            action="device.update",
            actor_user_id=actor.id,
            target_type="device",
            target_id=str(device.id),
            ip_address=ip_address,
            user_agent=user_agent,
            metadata={"changed": changed},
        )
    return device


async def revoke_device(
    db: AsyncSession,
    *,
    device: Device,
    actor: User,
    ip_address: str | None = None,
    user_agent: str | None = None,
) -> None:
    device.is_revoked = True
    device.unattended_enabled = False
    credentials = await db.execute(
        select(DeviceCredential).where(DeviceCredential.device_id == device.id)
    )
    for credential in credentials.scalars().all():
        credential.revoked_at = credential.revoked_at or utcnow()
    await audit.record(
        db,
        action="device.revoke",
        actor_user_id=actor.id,
        target_type="device",
        target_id=str(device.id),
        ip_address=ip_address,
        user_agent=user_agent,
        metadata={"device_uid": device.device_uid},
    )


async def heartbeat(db: AsyncSession, device: Device) -> None:
    device.last_seen_at = utcnow()


async def online_device_ids(db: AsyncSession) -> set[uuid.UUID]:
    from app.realtime.presence import get_presence_store

    return await get_presence_store().online_ids()

"""Device registration and lifecycle endpoints."""

from __future__ import annotations

import uuid

from fastapi import APIRouter, Request, status

from app.api.deps import CurrentDevice, CurrentUser, DbSession, PresenceDep, request_context
from app.core.errors import ForbiddenError
from app.core.ice_servers import build_ice_servers
from app.db.base import utcnow
from app.models import Device
from app.schemas.common import MessageResponse
from app.schemas.device import (
    DeviceMeOut,
    DeviceOut,
    DeviceRegisterRequest,
    DeviceRegisterResponse,
    DeviceUpdateRequest,
    HeartbeatResponse,
    PresenceOut,
)
from app.services import audit as audit_service
from app.services import device_service

router = APIRouter(prefix="/devices", tags=["devices"])


def _device_out(device: Device, online: bool) -> DeviceOut:
    data = DeviceOut.model_validate(device)
    data.online = online
    return data


@router.post("/register", response_model=DeviceRegisterResponse, status_code=status.HTTP_201_CREATED)
async def register_device(
    payload: DeviceRegisterRequest,
    request: Request,
    user: CurrentUser,
    db: DbSession,
) -> DeviceRegisterResponse:
    ip, ua = request_context(request)
    device, raw_token = await device_service.register_device(
        db, owner=user, payload=payload, ip_address=ip, user_agent=ua
    )
    return DeviceRegisterResponse(device=_device_out(device, False), device_token=raw_token)


@router.get("", response_model=list[DeviceOut])
async def list_devices(
    user: CurrentUser, db: DbSession, presence: PresenceDep
) -> list[DeviceOut]:
    devices = await device_service.list_owned_devices(db, user)
    online_ids = await presence.online_ids()
    return [_device_out(device, device.id in online_ids) for device in devices]


@router.get("/me", response_model=DeviceMeOut)
async def get_my_device(
    device: CurrentDevice, presence: PresenceDep
) -> DeviceMeOut:
    data = DeviceMeOut.model_validate(device)
    data.online = await presence.is_online(device.id)
    return data


@router.get("/ice-servers")
async def get_ice_servers(device: CurrentDevice) -> dict:
    servers = build_ice_servers(device.device_uid)
    expires_at = max(
        (server["expires_at"] for server in servers if "expires_at" in server),
        default=None,
    )
    return {"ice_servers": servers, "expires_at": expires_at}


@router.get("/presence/{device_uid}", response_model=PresenceOut)
async def get_presence_by_uid(
    device_uid: str, user: CurrentUser, db: DbSession, presence: PresenceDep
) -> PresenceOut:
    device = await device_service.get_device_by_uid(db, device_uid)
    return PresenceOut(
        device_uid=device.device_uid,
        online=await presence.is_online(device.id),
        last_seen_at=device.last_seen_at,
    )


@router.get("/{device_id}", response_model=DeviceOut)
async def get_device(
    device_id: uuid.UUID,
    user: CurrentUser,
    db: DbSession,
    presence: PresenceDep,
) -> DeviceOut:
    device = await device_service.get_owned_device(db, user, device_id)
    return _device_out(device, await presence.is_online(device.id))


@router.patch("/{device_id}", response_model=DeviceOut)
async def update_device(
    device_id: uuid.UUID,
    payload: DeviceUpdateRequest,
    request: Request,
    user: CurrentUser,
    db: DbSession,
    presence: PresenceDep,
) -> DeviceOut:
    ip, ua = request_context(request)
    device = await device_service.get_owned_device(db, user, device_id)
    device = await device_service.update_device(
        db,
        device=device,
        name=payload.name,
        unattended_enabled=payload.unattended_enabled,
        actor=user,
        ip_address=ip,
        user_agent=ua,
    )
    return _device_out(device, await presence.is_online(device.id))


@router.delete("/{device_id}", response_model=MessageResponse)
async def revoke_device(
    device_id: uuid.UUID,
    request: Request,
    user: CurrentUser,
    db: DbSession,
    presence: PresenceDep,
) -> MessageResponse:
    ip, ua = request_context(request)
    device = await device_service.get_owned_device(db, user, device_id)
    await device_service.revoke_device(
        db, device=device, actor=user, ip_address=ip, user_agent=ua
    )
    await presence.mark_offline(device.id)
    return MessageResponse(message="Device revoked")


@router.post("/{device_id}/heartbeat", response_model=HeartbeatResponse)
async def heartbeat(
    device_id: uuid.UUID,
    request: Request,
    device: CurrentDevice,
    db: DbSession,
    presence: PresenceDep,
) -> HeartbeatResponse:
    if device.id != device_id:
        raise ForbiddenError("Device token does not match the requested device")
    await device_service.heartbeat(db, device)
    await presence.touch(device.id)
    ip, ua = request_context(request)
    await audit_service.record(
        db,
        action="device.heartbeat",
        actor_device_id=device.id,
        actor_user_id=device.owner_id,
        target_type="device",
        target_id=str(device.id),
        ip_address=ip,
        user_agent=ua,
    )
    return HeartbeatResponse(device_uid=device.device_uid, online=True, server_time=utcnow())


__all__ = ["router"]

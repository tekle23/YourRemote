"""FastAPI dependencies for authentication and authorization."""

from __future__ import annotations

import uuid
from typing import Annotated

from fastapi import Depends, Header, Request
from fastapi.security import HTTPAuthorizationCredentials, HTTPBearer
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.errors import ForbiddenError, UnauthorizedError
from app.core.security import TokenError, decode_access_token, sha256_hex
from app.db.session import get_db
from app.models import Device, DeviceCredential, User
from app.realtime.presence import PresenceStore, get_presence_store

bearer_scheme = HTTPBearer(auto_error=False)

DbSession = Annotated[AsyncSession, Depends(get_db)]


async def get_current_user(
    db: DbSession,
    credentials: Annotated[HTTPAuthorizationCredentials | None, Depends(bearer_scheme)] = None,
) -> User:
    if credentials is None or credentials.scheme.lower() != "bearer":
        raise UnauthorizedError()
    try:
        payload = decode_access_token(credentials.credentials)
    except TokenError as exc:
        raise UnauthorizedError("Invalid or expired token", code=str(exc)) from exc
    try:
        user_id = uuid.UUID(str(payload["sub"]))
    except (KeyError, ValueError) as exc:
        raise UnauthorizedError("Invalid token payload") from exc
    user = await db.get(User, user_id)
    if user is None or not user.is_active:
        raise UnauthorizedError("Account is disabled")
    return user


CurrentUser = Annotated[User, Depends(get_current_user)]


async def get_current_superuser(user: CurrentUser) -> User:
    if not user.is_superuser:
        raise ForbiddenError("Administrator privileges required")
    return user


SuperUser = Annotated[User, Depends(get_current_superuser)]


async def get_current_device(
    db: DbSession,
    x_device_token: Annotated[str | None, Header(alias="X-Device-Token")] = None,
) -> Device:
    if not x_device_token:
        raise UnauthorizedError("Missing device token", code="device_auth_required")
    return await authenticate_device_token(db, x_device_token)


async def authenticate_device_token(db: AsyncSession, raw_token: str) -> Device:
    token_hash = sha256_hex(raw_token)
    result = await db.execute(
        select(DeviceCredential)
        .where(DeviceCredential.token_hash == token_hash)
        .where(DeviceCredential.revoked_at.is_(None))
    )
    credential = result.scalar_one_or_none()
    if credential is None:
        raise UnauthorizedError("Invalid device token", code="device_auth_failed")
    device = await db.get(Device, credential.device_id)
    if device is None or device.is_revoked:
        raise UnauthorizedError("Device is revoked", code="device_revoked")
    from app.db.base import utcnow

    if credential.expires_at is not None and credential.expires_at < utcnow():
        raise UnauthorizedError("Device token expired", code="device_token_expired")
    return device


CurrentDevice = Annotated[Device, Depends(get_current_device)]


def get_presence() -> PresenceStore:
    return get_presence_store()


PresenceDep = Annotated[PresenceStore, Depends(get_presence)]


def request_context(request: Request) -> tuple[str | None, str | None]:
    ip = None
    if request.headers.get("x-forwarded-for"):
        ip = request.headers["x-forwarded-for"].split(",")[0].strip()
    elif request.client:
        ip = request.client.host
    return ip, request.headers.get("user-agent")


__all__ = [
    "CurrentDevice",
    "CurrentUser",
    "DbSession",
    "PresenceDep",
    "SuperUser",
    "authenticate_device_token",
    "get_presence",
    "request_context",
]

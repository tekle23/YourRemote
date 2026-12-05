"""Admin API schemas."""

from __future__ import annotations

import uuid
from datetime import datetime

from pydantic import BaseModel, ConfigDict, EmailStr


class AdminUserOut(BaseModel):
    model_config = ConfigDict(from_attributes=True)

    id: uuid.UUID
    email: EmailStr
    full_name: str
    is_active: bool
    is_superuser: bool
    created_at: datetime


class AdminUserUpdate(BaseModel):
    is_active: bool | None = None
    is_superuser: bool | None = None


class AdminDeviceOut(BaseModel):
    model_config = ConfigDict(from_attributes=True)

    id: uuid.UUID
    device_uid: str
    name: str
    platform: str
    owner_id: uuid.UUID
    is_revoked: bool
    unattended_enabled: bool
    last_seen_at: datetime | None
    created_at: datetime
    online: bool = False


class AdminSessionOut(BaseModel):
    model_config = ConfigDict(from_attributes=True)

    id: uuid.UUID
    code: str
    status: str
    host_device_id: uuid.UUID
    controller_device_id: uuid.UUID
    requested_at: datetime
    ended_at: datetime | None


class OverviewOut(BaseModel):
    users: int
    devices: int
    online_devices: int
    active_sessions: int
    pending_sessions: int
    sessions_last_24h: int

"""Device schemas."""

from __future__ import annotations

import uuid
from datetime import datetime

from pydantic import BaseModel, ConfigDict, Field


class DeviceRegisterRequest(BaseModel):
    name: str = Field(min_length=1, max_length=200)
    platform: str = Field(default="windows", max_length=40)
    os_version: str = Field(default="", max_length=120)
    app_version: str = Field(default="0.1.0", max_length=40)
    public_key: str | None = Field(default=None, max_length=120)
    fingerprint: str | None = Field(default=None, max_length=120)
    organization_id: uuid.UUID | None = None


class DeviceOut(BaseModel):
    model_config = ConfigDict(from_attributes=True)

    id: uuid.UUID
    device_uid: str
    name: str
    platform: str
    os_version: str
    app_version: str
    fingerprint: str | None
    unattended_enabled: bool
    is_revoked: bool
    last_seen_at: datetime | None
    created_at: datetime
    online: bool = False


class DeviceRegisterResponse(BaseModel):
    device: DeviceOut
    device_token: str


class DeviceUpdateRequest(BaseModel):
    name: str | None = Field(default=None, min_length=1, max_length=200)
    unattended_enabled: bool | None = None


class DeviceMeOut(BaseModel):
    model_config = ConfigDict(from_attributes=True)

    id: uuid.UUID
    device_uid: str
    name: str
    platform: str
    os_version: str
    app_version: str
    owner_id: uuid.UUID
    unattended_enabled: bool
    online: bool = False


class HeartbeatResponse(BaseModel):
    device_uid: str
    online: bool
    server_time: datetime


class PresenceOut(BaseModel):
    device_uid: str
    online: bool
    last_seen_at: datetime | None = None

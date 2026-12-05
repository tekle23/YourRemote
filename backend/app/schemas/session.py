"""Session schemas."""

from __future__ import annotations

import uuid
from datetime import datetime
from typing import Any

from pydantic import BaseModel, ConfigDict, Field

from app.schemas import SessionPermissions


class SessionRequest(BaseModel):
    target_device_uid: str = Field(min_length=9, max_length=9, pattern=r"^\d{9}$")
    message: str | None = Field(default=None, max_length=500)
    requested_permissions: SessionPermissions | None = None


class SessionAcceptRequest(BaseModel):
    permissions: SessionPermissions | None = None


class SessionRejectRequest(BaseModel):
    reason: str = Field(default="user_declined", max_length=120)


class SessionTerminateRequest(BaseModel):
    reason: str = Field(default="user_hangup", max_length=120)


class ParticipantOut(BaseModel):
    model_config = ConfigDict(from_attributes=True)

    device_id: uuid.UUID
    user_id: uuid.UUID | None
    role: str
    joined_at: datetime
    left_at: datetime | None


class SessionOut(BaseModel):
    model_config = ConfigDict(from_attributes=True)

    id: uuid.UUID
    code: str
    status: str
    permissions: dict[str, Any]
    host_device_uid: str | None = None
    controller_device_uid: str | None = None
    requester_name: str | None = None
    target_name: str | None = None
    requested_at: datetime
    accepted_at: datetime | None
    started_at: datetime | None
    ended_at: datetime | None
    ended_reason: str | None
    expires_at: datetime | None


class SessionEventOut(BaseModel):
    model_config = ConfigDict(from_attributes=True)

    id: uuid.UUID
    event_type: str
    actor_device_id: uuid.UUID | None
    actor_user_id: uuid.UUID | None
    data: dict[str, Any]
    created_at: datetime


class SessionHistory(BaseModel):
    items: list[SessionOut]
    total: int
    limit: int
    offset: int

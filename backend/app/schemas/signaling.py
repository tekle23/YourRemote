"""WebSocket signaling message contracts and validation."""

from __future__ import annotations

import uuid
from typing import Any, Literal

from pydantic import BaseModel, ConfigDict, Field, ValidationError

from app.core.errors import ValidationAppError
from app.schemas import SessionPermissions


class _Base(BaseModel):
    model_config = ConfigDict(extra="ignore")

    type: str
    v: int = 1
    request_id: str | None = None


class AuthMessage(_Base):
    type: Literal["auth"]
    device_uid: str = Field(min_length=9, max_length=9, pattern=r"^\d{9}$")
    device_token: str = Field(min_length=10, max_length=512)
    client: dict[str, Any] | None = None


class PingMessage(_Base):
    type: Literal["ping"]


class SessionAcceptMessage(_Base):
    type: Literal["session.accept"]
    session_id: uuid.UUID
    permissions: SessionPermissions | None = None


class SessionRejectMessage(_Base):
    type: Literal["session.reject"]
    session_id: uuid.UUID
    reason: str = Field(default="user_declined", max_length=120)


class SessionTerminateMessage(_Base):
    type: Literal["session.terminate"]
    session_id: uuid.UUID
    reason: str = Field(default="user_hangup", max_length=120)


class WebRTCOfferMessage(_Base):
    type: Literal["webrtc.offer"]
    session_id: uuid.UUID
    sdp: str = Field(min_length=1, max_length=200_000)


class WebRTCAnswerMessage(_Base):
    type: Literal["webrtc.answer"]
    session_id: uuid.UUID
    sdp: str = Field(min_length=1, max_length=200_000)


class IceCandidate(BaseModel):
    candidate: str | None = None
    sdpMid: str | None = None
    sdpMLineIndex: int | None = None


class WebRTCIceMessage(_Base):
    type: Literal["webrtc.ice"]
    session_id: uuid.UUID
    candidate: IceCandidate | None = None


class InputEventMessage(_Base):
    type: Literal["input.event"]
    session_id: uuid.UUID
    event: dict[str, Any]


class ClipboardSyncMessage(_Base):
    type: Literal["clipboard.sync"]
    session_id: uuid.UUID
    direction: Literal["offer", "apply"] = "offer"
    mime: str = Field(default="text/plain", max_length=120)
    data: str = Field(default="", max_length=1_000_000)


class ChatMessage(_Base):
    type: Literal["chat.message"]
    session_id: uuid.UUID
    text: str = Field(min_length=1, max_length=4_000)


INBOUND_TYPES: dict[str, type[_Base]] = {
    "auth": AuthMessage,
    "ping": PingMessage,
    "session.accept": SessionAcceptMessage,
    "session.reject": SessionRejectMessage,
    "session.terminate": SessionTerminateMessage,
    "webrtc.offer": WebRTCOfferMessage,
    "webrtc.answer": WebRTCAnswerMessage,
    "webrtc.ice": WebRTCIceMessage,
    "input.event": InputEventMessage,
    "clipboard.sync": ClipboardSyncMessage,
    "chat.message": ChatMessage,
}


def parse_inbound(raw: Any) -> _Base:
    if not isinstance(raw, dict):
        raise ValidationAppError("Message must be a JSON object", code="invalid_message")
    message_type = raw.get("type")
    if not isinstance(message_type, str):
        raise ValidationAppError("Missing message type", code="invalid_message")
    model = INBOUND_TYPES.get(message_type)
    if model is None:
        raise ValidationAppError(
            f"Unknown message type: {message_type}", code="unknown_message_type"
        )
    try:
        return model.model_validate(raw)
    except ValidationError as exc:
        raise ValidationAppError(
            str(exc.errors()[0].get("msg", "invalid")), code="invalid_message"
        ) from exc

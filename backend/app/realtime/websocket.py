"""WebSocket signaling endpoint.

Frames carry identity, presence, session state and WebRTC negotiation only. Media and
DataChannels remain peer-to-peer (or TURN-relayed) and end-to-end encrypted.
"""

from __future__ import annotations

import asyncio
import json
import logging
import uuid
from datetime import UTC, datetime

from fastapi import APIRouter, WebSocket, WebSocketDisconnect
from starlette.websockets import WebSocketState

from app.api.deps import authenticate_device_token
from app.core.errors import AppError, ForbiddenError
from app.core.ice_servers import build_ice_servers
from app.db.session import async_session_maker
from app.models import Device, RemoteSession, SessionStatus
from app.realtime.manager import manager
from app.realtime.presence import get_presence_store
from app.schemas.signaling import (
    AuthMessage,
    ChatMessage,
    ClipboardSyncMessage,
    InputEventMessage,
    PingMessage,
    SessionAcceptMessage,
    SessionRejectMessage,
    SessionTerminateMessage,
    WebRTCAnswerMessage,
    WebRTCIceMessage,
    WebRTCOfferMessage,
    parse_inbound,
)
from app.services import session_service

logger = logging.getLogger(__name__)

router = APIRouter(tags=["signaling"])

AUTH_TIMEOUT_SECONDS = 10
IDLE_TIMEOUT_SECONDS = 90
MAX_FRAME_BYTES = 256 * 1024


async def _error(
    websocket: WebSocket,
    code: str,
    message: str,
    *,
    request_type: str | None = None,
    request_id: str | None = None,
) -> None:
    payload: dict = {"type": "error", "v": 1, "code": code, "message": message}
    if request_type:
        payload["request_type"] = request_type
    if request_id:
        payload["request_id"] = request_id
    if websocket.application_state == WebSocketState.CONNECTED:
        await websocket.send_json(payload)


async def _peer_device_id(session: RemoteSession, device: Device) -> uuid.UUID:
    if device.id == session.host_device_id:
        return session.controller_device_id
    return session.host_device_id


async def _relay(
    device: Device, session: RemoteSession, message: dict, *, require_permission: str | None = None
) -> None:
    if session.status not in (SessionStatus.ACCEPTED.value, SessionStatus.ACTIVE.value):
        raise ForbiddenError("Session is not active", code="invalid_state")
    if require_permission:
        permissions = session.permissions or {}
        if not permissions.get(require_permission):
            raise ForbiddenError(
                f"Permission '{require_permission}' is not granted", code="forbidden"
            )
    outgoing = dict(message)
    outgoing["from_device_uid"] = device.device_uid
    peer_id = await _peer_device_id(session, device)
    await manager.send(peer_id, outgoing)


async def _broadcast_presence(presence, device: Device, status: str) -> None:
    payload = {
        "type": "presence",
        "v": 1,
        "device_uid": device.device_uid,
        "status": status,
        "last_seen_at": device.last_seen_at.isoformat() if device.last_seen_at else None,
    }
    await manager.broadcast(payload)


async def _handle_session_message(
    db, device: Device, message, websocket: WebSocket
) -> None:
    if isinstance(message, SessionAcceptMessage):
        session = await session_service.get_session_for_device(
            db, session_id=message.session_id, device=device
        )
        if device.id != session.host_device_id:
            raise ForbiddenError("Only the host may accept a session")
        session = await session_service.accept_session(
            db,
            session=session,
            permissions=message.permissions,
            actor_device_id=device.id,
            actor_user_id=device.owner_id,
        )
        await db.commit()
        host = await db.get(Device, session.host_device_id)
        controller = await db.get(Device, session.controller_device_id)
        for target, peer in ((host, controller), (controller, host)):
            if target is None:
                continue
            await manager.send(
                target.id,
                {
                    "type": "session.accepted",
                    "v": 1,
                    "session_id": str(session.id),
                    "permissions": session.permissions,
                    "peer_device_uid": peer.device_uid if peer else None,
                    "expires_at": session.expires_at.isoformat()
                    if session.expires_at
                    else None,
                },
            )
    elif isinstance(message, SessionRejectMessage):
        session = await session_service.get_session_for_device(
            db, session_id=message.session_id, device=device
        )
        if device.id != session.host_device_id:
            raise ForbiddenError("Only the host may reject a session")
        session = await session_service.reject_session(
            db,
            session=session,
            reason=message.reason,
            actor_device_id=device.id,
            actor_user_id=device.owner_id,
        )
        await db.commit()
        await manager.send(
            session.controller_device_id,
            {
                "type": "session.rejected",
                "v": 1,
                "session_id": str(session.id),
                "reason": message.reason,
            },
        )
    elif isinstance(message, SessionTerminateMessage):
        session = await session_service.get_session_for_device(
            db, session_id=message.session_id, device=device
        )
        session = await session_service.terminate_session(
            db,
            session=session,
            reason=message.reason,
            actor_device_id=device.id,
            actor_user_id=device.owner_id,
        )
        await db.commit()
        peer_id = await _peer_device_id(session, device)
        await manager.send(
            peer_id,
            {
                "type": "session.terminated",
                "v": 1,
                "session_id": str(session.id),
                "reason": message.reason,
            },
        )


async def _handle_webrtc(db, device: Device, message) -> None:
    session = await session_service.get_session_for_device(
        db, session_id=message.session_id, device=device
    )
    if isinstance(message, WebRTCOfferMessage):
        await _relay(device, session, {"type": "webrtc.offer", "v": 1, "session_id": str(session.id), "sdp": message.sdp})
        await session_service.mark_active(db, session=session, device=device)
        await db.commit()
    elif isinstance(message, WebRTCAnswerMessage):
        await _relay(device, session, {"type": "webrtc.answer", "v": 1, "session_id": str(session.id), "sdp": message.sdp})
        await session_service.mark_active(db, session=session, device=device)
        await db.commit()
    elif isinstance(message, WebRTCIceMessage):
        candidate = message.candidate.model_dump() if message.candidate else None
        await _relay(
            device,
            session,
            {
                "type": "webrtc.ice",
                "v": 1,
                "session_id": str(session.id),
                "candidate": candidate,
            },
        )


@router.websocket("/signaling")
async def signaling(websocket: WebSocket) -> None:
    await websocket.accept()
    presence = get_presence_store()
    device: Device | None = None

    try:
        raw = await asyncio.wait_for(websocket.receive_text(), timeout=AUTH_TIMEOUT_SECONDS)
    except (TimeoutError, WebSocketDisconnect):
        await websocket.close(code=4401, reason="authentication timeout")
        return

    try:
        message = parse_inbound(json.loads(raw))
        if not isinstance(message, AuthMessage):
            await _error(websocket, "auth_failed", "First frame must be authentication")
            await websocket.close(code=4401)
            return
        async with async_session_maker() as db:
            authenticated = await authenticate_device_token(db, message.device_token)
            if authenticated.device_uid != message.device_uid:
                await _error(websocket, "auth_failed", "Device ID does not match token")
                await websocket.close(code=4401)
                return
            device = authenticated
            others: list[str] = []
            for other_id in await presence.online_ids():
                if other_id == device.id:
                    continue
                other = await db.get(Device, other_id)
                if other is not None:
                    others.append(other.device_uid)
            await websocket.send_json(
                {
                    "type": "auth.ok",
                    "v": 1,
                    "device": {
                        "id": str(device.id),
                        "device_uid": device.device_uid,
                        "name": device.name,
                    },
                    "ice_servers": build_ice_servers(device.device_uid),
                    "online_device_uids": others,
                    "server_time": datetime.now(UTC).isoformat(),
                }
            )
    except AppError as exc:
        await _error(websocket, "auth_failed", exc.message)
        await websocket.close(code=4401)
        return
    except Exception:
        logger.exception("Signaling authentication failed")
        await _error(websocket, "auth_failed", "Authentication failed")
        await websocket.close(code=4401)
        return

    if device is None:
        await websocket.close(code=4401)
        return

    await manager.connect(device.id, device.device_uid, websocket)
    await presence.mark_online(device.id)
    async with async_session_maker() as db:
        stored = await db.get(Device, device.id)
        if stored is not None:
            from app.db.base import utcnow

            stored.last_seen_at = utcnow()
            await db.commit()
    await _broadcast_presence(presence, device, "online")

    try:
        while True:
            try:
                raw = await asyncio.wait_for(
                    websocket.receive_text(), timeout=IDLE_TIMEOUT_SECONDS
                )
            except TimeoutError:
                await presence.mark_offline(device.id)
                await websocket.close(code=4408, reason="idle timeout")
                break

            if len(raw.encode("utf-8")) > MAX_FRAME_BYTES:
                await _error(websocket, "invalid_message", "Frame too large")
                continue

            try:
                inbound = parse_inbound(json.loads(raw))
            except AppError as exc:
                await _error(websocket, exc.code, exc.message)
                continue
            except json.JSONDecodeError:
                await _error(websocket, "invalid_message", "Invalid JSON")
                continue

            await presence.touch(device.id)

            if isinstance(inbound, PingMessage):
                await websocket.send_json({"type": "pong", "v": 1})
                continue

            try:
                async with async_session_maker() as db:
                    if isinstance(
                        inbound,
                        (SessionAcceptMessage, SessionRejectMessage, SessionTerminateMessage),
                    ):
                        await _handle_session_message(db, device, inbound, websocket)
                    elif isinstance(
                        inbound, (WebRTCOfferMessage, WebRTCAnswerMessage, WebRTCIceMessage)
                    ):
                        await _handle_webrtc(db, device, inbound)
                    elif isinstance(inbound, InputEventMessage):
                        session = await session_service.get_session_for_device(
                            db, session_id=inbound.session_id, device=device
                        )
                        await _relay(
                            device,
                            session,
                            {
                                "type": "input.event",
                                "v": 1,
                                "session_id": str(session.id),
                                "event": inbound.event,
                            },
                            require_permission="control",
                        )
                    elif isinstance(inbound, ClipboardSyncMessage):
                        session = await session_service.get_session_for_device(
                            db, session_id=inbound.session_id, device=device
                        )
                        await _relay(
                            device,
                            session,
                            {
                                "type": "clipboard.sync",
                                "v": 1,
                                "session_id": str(session.id),
                                "direction": inbound.direction,
                                "mime": inbound.mime,
                                "data": inbound.data,
                            },
                            require_permission="clipboard",
                        )
                    elif isinstance(inbound, ChatMessage):
                        session = await session_service.get_session_for_device(
                            db, session_id=inbound.session_id, device=device
                        )
                        await _relay(
                            device,
                            session,
                            {
                                "type": "chat.message",
                                "v": 1,
                                "session_id": str(session.id),
                                "text": inbound.text,
                            },
                        )
            except AppError as exc:
                await _error(
                    websocket,
                    exc.code,
                    exc.message,
                    request_type=inbound.type,
                    request_id=inbound.request_id,
                )
            except Exception:
                logger.exception("Signaling message handling failed")
                await _error(
                    websocket,
                    "internal_error",
                    "Internal error",
                    request_type=inbound.type,
                    request_id=inbound.request_id,
                )
    except WebSocketDisconnect:
        pass
    finally:
        await manager.disconnect(device.id, websocket)
        await presence.mark_offline(device.id)
        await _broadcast_presence(presence, device, "offline")

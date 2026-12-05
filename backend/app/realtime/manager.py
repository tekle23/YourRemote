"""Node-local WebSocket connection registry."""

from __future__ import annotations

import asyncio
import logging
import uuid
from typing import Any

from fastapi import WebSocket

logger = logging.getLogger(__name__)


class ConnectionManager:
    """Keeps one websocket per device and provides targeted fan-out.

    Media and DataChannels never pass through here; only signaling frames do. In a
    multi-node deployment this registry remains node-local and session messages are bridged
    over Redis pub/sub (Phase 4).
    """

    def __init__(self) -> None:
        self._connections: dict[uuid.UUID, WebSocket] = {}
        self._uids: dict[uuid.UUID, str] = {}
        self._send_locks: dict[uuid.UUID, asyncio.Lock] = {}
        self._lock = asyncio.Lock()

    async def connect(self, device_id: uuid.UUID, device_uid: str, websocket: WebSocket) -> None:
        async with self._lock:
            previous = self._connections.get(device_id)
            self._connections[device_id] = websocket
            self._uids[device_id] = device_uid
            self._send_locks.setdefault(device_id, asyncio.Lock())
        if previous is not None and previous is not websocket:
            try:
                await previous.close(code=4000, reason="replaced by a newer connection")
            except Exception:  # pragma: no cover - best effort
                logger.debug("Failed closing previous socket for device %s", device_id)

    async def disconnect(self, device_id: uuid.UUID, websocket: WebSocket | None = None) -> None:
        async with self._lock:
            current = self._connections.get(device_id)
            if current is None:
                return
            if websocket is not None and current is not websocket:
                return
            self._connections.pop(device_id, None)
            self._uids.pop(device_id, None)
            self._send_locks.pop(device_id, None)

    def is_connected(self, device_id: uuid.UUID) -> bool:
        return device_id in self._connections

    def device_uid(self, device_id: uuid.UUID) -> str | None:
        return self._uids.get(device_id)

    def connected_ids(self) -> list[uuid.UUID]:
        return list(self._connections)

    async def send(self, device_id: uuid.UUID, payload: dict[str, Any]) -> bool:
        websocket = self._connections.get(device_id)
        if websocket is None:
            return False
        lock = self._send_locks.setdefault(device_id, asyncio.Lock())
        async with lock:
            try:
                await websocket.send_json(payload)
                return True
            except Exception:
                logger.debug("Dropping dead connection for device %s", device_id)
                await self.disconnect(device_id, websocket)
                return False

    async def broadcast(self, payload: dict[str, Any]) -> None:
        for device_id in list(self._connections):
            await self.send(device_id, payload)


manager = ConnectionManager()

"""Device presence store (Redis with in-memory fallback)."""

from __future__ import annotations

import time
import uuid
from abc import ABC, abstractmethod

from app.core.config import settings


class PresenceStore(ABC):
    @abstractmethod
    async def mark_online(self, device_id: uuid.UUID) -> None: ...

    @abstractmethod
    async def touch(self, device_id: uuid.UUID) -> None: ...

    @abstractmethod
    async def mark_offline(self, device_id: uuid.UUID) -> None: ...

    @abstractmethod
    async def is_online(self, device_id: uuid.UUID) -> bool: ...

    @abstractmethod
    async def online_ids(self) -> set[uuid.UUID]: ...

    @abstractmethod
    async def close(self) -> None: ...


class InMemoryPresenceStore(PresenceStore):
    def __init__(self, ttl_seconds: int) -> None:
        self.ttl = ttl_seconds
        self._expiry: dict[uuid.UUID, float] = {}

    def _alive(self, device_id: uuid.UUID) -> bool:
        expires = self._expiry.get(device_id)
        if expires is None:
            return False
        if expires < time.monotonic():
            self._expiry.pop(device_id, None)
            return False
        return True

    async def mark_online(self, device_id: uuid.UUID) -> None:
        self._expiry[device_id] = time.monotonic() + self.ttl

    async def touch(self, device_id: uuid.UUID) -> None:
        await self.mark_online(device_id)

    async def mark_offline(self, device_id: uuid.UUID) -> None:
        self._expiry.pop(device_id, None)

    async def is_online(self, device_id: uuid.UUID) -> bool:
        return self._alive(device_id)

    async def online_ids(self) -> set[uuid.UUID]:
        return {device_id for device_id in list(self._expiry) if self._alive(device_id)}

    async def close(self) -> None:
        self._expiry.clear()


class RedisPresenceStore(PresenceStore):
    def __init__(self, redis_client, ttl_seconds: int) -> None:  # type: ignore[no-untyped-def]
        self.redis = redis_client
        self.ttl = ttl_seconds

    @staticmethod
    def _key(device_id: uuid.UUID) -> str:
        return f"presence:device:{device_id}"

    async def mark_online(self, device_id: uuid.UUID) -> None:
        await self.redis.set(self._key(device_id), "1", ex=self.ttl)
        await self.redis.zadd("presence:devices", {str(device_id): time.time()})

    async def touch(self, device_id: uuid.UUID) -> None:
        await self.mark_online(device_id)

    async def mark_offline(self, device_id: uuid.UUID) -> None:
        await self.redis.delete(self._key(device_id))
        await self.redis.zrem("presence:devices", str(device_id))

    async def is_online(self, device_id: uuid.UUID) -> bool:
        return bool(await self.redis.exists(self._key(device_id)))

    async def online_ids(self) -> set[uuid.UUID]:
        keys = await self.redis.keys("presence:device:*")
        result: set[uuid.UUID] = set()
        for key in keys:
            if isinstance(key, bytes):
                key = key.decode()
            try:
                result.add(uuid.UUID(key.rsplit(":", 1)[1]))
            except (ValueError, IndexError):
                continue
        return result

    async def close(self) -> None:
        await self.redis.aclose()


_store: PresenceStore | None = None


def get_presence_store() -> PresenceStore:
    global _store
    if _store is None:
        if settings.redis_url:
            import redis.asyncio as redis

            client = redis.from_url(settings.redis_url, decode_responses=True)
            _store = RedisPresenceStore(client, settings.device_online_ttl_seconds)
        else:
            _store = InMemoryPresenceStore(settings.device_online_ttl_seconds)
    return _store


async def shutdown_presence_store() -> None:
    global _store
    if _store is not None:
        await _store.close()
        _store = None

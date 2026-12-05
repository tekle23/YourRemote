"""Lightweight per-IP rate limiting.

An in-process sliding-window limiter is sufficient for a single API node and keeps the
development environment dependency free. Multi-node deployments rely on Nginx limits and
can be upgraded to Redis-backed counters without changing call sites.
"""

from __future__ import annotations

import time
from collections import defaultdict, deque

from fastapi import Request

from app.core.config import settings
from app.core.errors import RateLimitError


class SlidingWindowLimiter:
    def __init__(self, limit: int, window_seconds: int = 60) -> None:
        self.limit = limit
        self.window = window_seconds
        self._hits: dict[str, deque[float]] = defaultdict(deque)

    def check(self, key: str) -> None:
        now = time.monotonic()
        bucket = self._hits[key]
        cutoff = now - self.window
        while bucket and bucket[0] < cutoff:
            bucket.popleft()
        if len(bucket) >= self.limit:
            retry = max(1, int(bucket[0] + self.window - now))
            raise RateLimitError(f"Too many requests, retry in {retry}s")
        bucket.append(now)


auth_limiter = SlidingWindowLimiter(settings.rate_limit_auth_per_minute)
api_limiter = SlidingWindowLimiter(settings.rate_limit_api_per_minute)
session_limiter = SlidingWindowLimiter(settings.rate_limit_session_requests_per_minute)


def client_ip(request: Request) -> str:
    forwarded = request.headers.get("x-forwarded-for")
    if forwarded:
        return forwarded.split(",")[0].strip()
    if request.client:
        return request.client.host
    return "unknown"


def limit_auth(request: Request) -> None:
    auth_limiter.check(client_ip(request))


def limit_api(request: Request) -> None:
    api_limiter.check(client_ip(request))


def limit_sessions(request: Request) -> None:
    session_limiter.check(client_ip(request))

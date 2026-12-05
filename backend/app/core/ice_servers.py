"""Build STUN/TURN ICE server configuration."""

from __future__ import annotations

import base64
import hashlib
import hmac
import time

from app.core.config import settings


def build_ice_servers(device_uid: str) -> list[dict]:
    servers: list[dict] = []
    if settings.stun_urls:
        servers.append({"urls": settings.stun_urls})

    if not settings.turn_url:
        return servers

    if settings.turn_secret:
        ttl = max(60, settings.turn_credential_ttl_seconds)
        expires_at = int(time.time()) + ttl
        username = f"{expires_at}:{device_uid}"
        credential = base64.b64encode(
            hmac.new(
                settings.turn_secret.encode("utf-8"),
                username.encode("utf-8"),
                hashlib.sha1,
            ).digest()
        ).decode("ascii")
        servers.append(
            {
                "urls": [settings.turn_url],
                "username": username,
                "credential": credential,
                "expires_at": expires_at,
            }
        )
    elif settings.turn_username:
        servers.append(
            {
                "urls": [settings.turn_url],
                "username": settings.turn_username,
                "credential": settings.turn_password or "",
            }
        )

    return servers

"""Application configuration loaded from environment variables."""

from __future__ import annotations

from functools import lru_cache
from typing import Literal

from pydantic import Field, field_validator
from pydantic_settings import BaseSettings, SettingsConfigDict


class Settings(BaseSettings):
    """Strongly typed settings sourced from the environment (and optional .env)."""

    model_config = SettingsConfigDict(
        env_file=(".env", "../.env"),
        env_file_encoding="utf-8",
        extra="ignore",
        case_sensitive=False,
    )

    # Core
    environment: Literal["development", "staging", "production", "test"] = "development"
    debug: bool = False
    app_name: str = "YourRemote API"
    api_v1_prefix: str = "/api/v1"
    public_base_url: str = "http://localhost:8000"
    frontend_url: str = "http://localhost:1420"
    cors_origins: list[str] = Field(default_factory=lambda: ["http://localhost:1420"])

    # Auth
    secret_key: str = "change-me-development-only-change-me-development-only"
    access_token_expire_minutes: int = 15
    refresh_token_expire_days: int = 30
    password_reset_expire_minutes: int = 30
    jwt_algorithm: str = "HS256"
    jwt_issuer: str = "yourremote"
    jwt_audience: str = "yourremote-api"

    # Database
    database_url: str = (
        "postgresql+psycopg://yourremote:yourremote-dev-password@localhost:5432/yourremote"
    )
    db_echo: bool = False
    auto_create_tables: bool = True

    # Redis / presence
    redis_url: str | None = None
    device_online_ttl_seconds: int = 45

    # WebRTC / TURN
    stun_urls: list[str] = Field(default_factory=lambda: ["stun:stun.l.google.com:19302"])
    turn_url: str | None = None
    turn_username: str | None = None
    turn_password: str | None = None
    turn_secret: str | None = None
    turn_credential_ttl_seconds: int = 3600
    turn_tls_port: int = 5349

    # Rate limits (per client IP per minute)
    rate_limit_auth_per_minute: int = 20
    rate_limit_api_per_minute: int = 240
    rate_limit_session_requests_per_minute: int = 20

    # Bootstrap admin
    admin_email: str = "admin@yourremote.local"
    admin_password: str = "change-me-admin-password"
    admin_name: str = "Administrator"

    @field_validator("cors_origins", "stun_urls", mode="before")
    @classmethod
    def _split_list(cls, value: object) -> object:
        if isinstance(value, str):
            raw = value.strip()
            if raw.startswith("["):
                import json

                return json.loads(raw)
            return [item.strip() for item in raw.split(",") if item.strip()]
        return value

    @field_validator("secret_key")
    @classmethod
    def _warn_weak_secret(cls, value: str) -> str:
        if len(value) < 32:
            raise ValueError("SECRET_KEY must be at least 32 characters")
        return value

    @property
    def is_production(self) -> bool:
        return self.environment == "production"

    @property
    def database_url_sync(self) -> str:
        return self.database_url


@lru_cache
def get_settings() -> Settings:
    return Settings()


settings = get_settings()

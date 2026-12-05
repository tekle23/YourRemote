"""Device identity, credentials and per-device permission grants."""

from __future__ import annotations

import uuid
from datetime import datetime

from sqlalchemy import (
    Boolean,
    DateTime,
    ForeignKey,
    Integer,
    String,
    UniqueConstraint,
    Uuid,
)
from sqlalchemy.orm import Mapped, mapped_column, relationship

from app.db.base import Base, utcnow


class Device(Base):
    __tablename__ = "devices"

    id: Mapped[uuid.UUID] = mapped_column(Uuid, primary_key=True, default=uuid.uuid4)
    owner_id: Mapped[uuid.UUID] = mapped_column(
        Uuid, ForeignKey("users.id", ondelete="CASCADE"), index=True, nullable=False
    )
    organization_id: Mapped[uuid.UUID | None] = mapped_column(
        Uuid, ForeignKey("organizations.id", ondelete="SET NULL"), index=True, nullable=True
    )
    # Human-facing, non-secret public identifier (9 digits). Never used for auth.
    device_uid: Mapped[str] = mapped_column(String(9), unique=True, index=True, nullable=False)
    name: Mapped[str] = mapped_column(String(200), nullable=False, default="My computer")
    platform: Mapped[str] = mapped_column(String(40), nullable=False, default="windows")
    os_version: Mapped[str] = mapped_column(String(120), nullable=False, default="")
    app_version: Mapped[str] = mapped_column(String(40), nullable=False, default="0.1.0")
    public_key: Mapped[str | None] = mapped_column(String(120), nullable=True)
    fingerprint: Mapped[str | None] = mapped_column(String(120), nullable=True)
    unattended_enabled: Mapped[bool] = mapped_column(Boolean, nullable=False, default=False)
    is_revoked: Mapped[bool] = mapped_column(Boolean, nullable=False, default=False)
    last_seen_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)
    created_at: Mapped[datetime] = mapped_column(
        DateTime(timezone=True), nullable=False, default=utcnow
    )
    updated_at: Mapped[datetime] = mapped_column(
        DateTime(timezone=True), nullable=False, default=utcnow, onupdate=utcnow
    )

    owner: Mapped[User] = relationship(back_populates="devices")  # noqa: F821
    credentials: Mapped[list[DeviceCredential]] = relationship(
        back_populates="device", cascade="all, delete-orphan"
    )
    permissions: Mapped[list[DevicePermission]] = relationship(
        back_populates="device", cascade="all, delete-orphan"
    )


class DeviceCredential(Base):
    __tablename__ = "device_credentials"

    id: Mapped[uuid.UUID] = mapped_column(Uuid, primary_key=True, default=uuid.uuid4)
    device_id: Mapped[uuid.UUID] = mapped_column(
        Uuid, ForeignKey("devices.id", ondelete="CASCADE"), index=True, nullable=False
    )
    # SHA-256 hex digest of the opaque device token. The raw token is never persisted.
    token_hash: Mapped[str] = mapped_column(String(64), unique=True, index=True, nullable=False)
    label: Mapped[str] = mapped_column(String(120), nullable=False, default="default")
    expires_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)
    revoked_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)
    created_at: Mapped[datetime] = mapped_column(
        DateTime(timezone=True), nullable=False, default=utcnow
    )

    device: Mapped[Device] = relationship(back_populates="credentials")


class DevicePermission(Base):
    """Explicit grant allowing a user (and their devices) to reach a device unattended."""

    __tablename__ = "device_permissions"
    __table_args__ = (UniqueConstraint("device_id", "grantee_user_id", name="uq_device_grantee"),)

    id: Mapped[uuid.UUID] = mapped_column(Uuid, primary_key=True, default=uuid.uuid4)
    device_id: Mapped[uuid.UUID] = mapped_column(
        Uuid, ForeignKey("devices.id", ondelete="CASCADE"), index=True, nullable=False
    )
    grantee_user_id: Mapped[uuid.UUID] = mapped_column(
        Uuid, ForeignKey("users.id", ondelete="CASCADE"), index=True, nullable=False
    )
    can_view: Mapped[bool] = mapped_column(Boolean, nullable=False, default=True)
    can_control: Mapped[bool] = mapped_column(Boolean, nullable=False, default=False)
    can_transfer_files: Mapped[bool] = mapped_column(Boolean, nullable=False, default=False)
    can_sync_clipboard: Mapped[bool] = mapped_column(Boolean, nullable=False, default=False)
    max_sessions: Mapped[int] = mapped_column(Integer, nullable=False, default=1)
    expires_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)
    created_at: Mapped[datetime] = mapped_column(
        DateTime(timezone=True), nullable=False, default=utcnow
    )

    device: Mapped[Device] = relationship(back_populates="permissions")

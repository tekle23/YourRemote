"""Authentication, registration and refresh-token rotation."""

from __future__ import annotations

import re
import uuid
from datetime import UTC, datetime, timedelta

import jwt
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.config import settings
from app.core.errors import ConflictError, UnauthorizedError
from app.core.security import (
    create_access_token,
    generate_refresh_token,
    hash_password,
    needs_rehash,
    sha256_hex,
    verify_password,
)
from app.db.base import utcnow
from app.models import Organization, OrganizationMember, RefreshToken, User
from app.services import audit


def _as_aware(value: datetime) -> datetime:
    if value.tzinfo is None:
        return value.replace(tzinfo=UTC)
    return value


def _slugify(value: str) -> str:
    slug = re.sub(r"[^a-z0-9]+", "-", value.lower()).strip("-")
    return slug or "workspace"


async def register_user(
    db: AsyncSession,
    *,
    email: str,
    password: str,
    full_name: str,
    ip_address: str | None = None,
    user_agent: str | None = None,
) -> User:
    normalized = email.lower().strip()
    existing = await db.execute(select(User.id).where(User.email == normalized))
    if existing.scalar_one_or_none() is not None:
        raise ConflictError("An account with this email already exists", code="email_taken")

    user = User(
        email=normalized,
        password_hash=hash_password(password),
        full_name=full_name.strip(),
    )
    db.add(user)
    await db.flush()

    slug = f"{_slugify(full_name or normalized.split('@')[0])}-{uuid.uuid4().hex[:8]}"
    organization = Organization(name=f"{full_name or 'Personal'} workspace", slug=slug)
    db.add(organization)
    await db.flush()
    db.add(
        OrganizationMember(
            organization_id=organization.id,
            user_id=user.id,
            role="owner",
        )
    )
    await audit.record(
        db,
        action="auth.register",
        actor_user_id=user.id,
        target_type="user",
        target_id=str(user.id),
        ip_address=ip_address,
        user_agent=user_agent,
    )
    await db.flush()
    return user


async def authenticate(
    db: AsyncSession,
    *,
    email: str,
    password: str,
    ip_address: str | None = None,
    user_agent: str | None = None,
) -> User:
    normalized = email.lower().strip()
    result = await db.execute(select(User).where(User.email == normalized))
    user = result.scalar_one_or_none()
    if user is None or not verify_password(password, user.password_hash):
        await audit.record(
            db,
            action="auth.login_failed",
            target_type="user",
            target_id=normalized,
            ip_address=ip_address,
            user_agent=user_agent,
        )
        # Persist the audit trail even though the request is rejected.
        await db.commit()
        raise UnauthorizedError("Invalid email or password", code="invalid_credentials")
    if not user.is_active:
        raise UnauthorizedError("Account is disabled", code="account_disabled")

    if needs_rehash(user.password_hash):
        user.password_hash = hash_password(password)

    await audit.record(
        db,
        action="auth.login",
        actor_user_id=user.id,
        target_type="user",
        target_id=str(user.id),
        ip_address=ip_address,
        user_agent=user_agent,
    )
    return user


async def issue_token_pair(
    db: AsyncSession,
    *,
    user: User,
    ip_address: str | None = None,
    user_agent: str | None = None,
    family_id: uuid.UUID | None = None,
    parent_id: uuid.UUID | None = None,
) -> dict:
    access_token, access_expires = create_access_token(user_id=user.id)
    raw_refresh = generate_refresh_token()
    refresh_expires = utcnow() + timedelta(days=settings.refresh_token_expire_days)
    record = RefreshToken(
        user_id=user.id,
        token_hash=sha256_hex(raw_refresh),
        family_id=family_id or uuid.uuid4(),
        parent_id=parent_id,
        expires_at=refresh_expires,
        ip_address=ip_address,
        user_agent=user_agent[:400] if user_agent else None,
    )
    db.add(record)
    await db.flush()
    return {
        "access_token": access_token,
        "token_type": "bearer",
        "expires_at": access_expires,
        "refresh_token": raw_refresh,
        "refresh_expires_at": refresh_expires,
    }


async def rotate_refresh_token(
    db: AsyncSession,
    *,
    raw_refresh: str,
    ip_address: str | None = None,
    user_agent: str | None = None,
) -> dict:
    token_hash = sha256_hex(raw_refresh)
    result = await db.execute(select(RefreshToken).where(RefreshToken.token_hash == token_hash))
    stored = result.scalar_one_or_none()
    if stored is None:
        raise UnauthorizedError("Invalid refresh token", code="invalid_refresh_token")

    if stored.revoked_at is not None:
        # Token reuse: revoke the whole family to contain theft.
        family = await db.execute(
            select(RefreshToken).where(RefreshToken.family_id == stored.family_id)
        )
        for token in family.scalars().all():
            if token.revoked_at is None:
                token.revoked_at = utcnow()
        await audit.record(
            db,
            action="auth.refresh_reuse_detected",
            actor_user_id=stored.user_id,
            target_type="refresh_token",
            target_id=str(stored.id),
            ip_address=ip_address,
            user_agent=user_agent,
            metadata={"family_id": str(stored.family_id)},
        )
        # Commit the family revocation before rejecting the request.
        await db.commit()
        raise UnauthorizedError("Refresh token reuse detected", code="refresh_reuse")

    if _as_aware(stored.expires_at) < utcnow():
        raise UnauthorizedError("Refresh token expired", code="refresh_expired")

    user = await db.get(User, stored.user_id)
    if user is None or not user.is_active:
        raise UnauthorizedError("Account is disabled", code="account_disabled")

    stored.revoked_at = utcnow()
    pair = await issue_token_pair(
        db,
        user=user,
        ip_address=ip_address,
        user_agent=user_agent,
        family_id=stored.family_id,
        parent_id=stored.id,
    )
    return pair


async def revoke_refresh_token(
    db: AsyncSession,
    *,
    raw_refresh: str,
    user_id: uuid.UUID | None = None,
    ip_address: str | None = None,
    user_agent: str | None = None,
) -> None:
    token_hash = sha256_hex(raw_refresh)
    result = await db.execute(select(RefreshToken).where(RefreshToken.token_hash == token_hash))
    stored = result.scalar_one_or_none()
    if stored is None:
        return
    if user_id is not None and stored.user_id != user_id:
        return
    if stored.revoked_at is None:
        stored.revoked_at = utcnow()
        await audit.record(
            db,
            action="auth.logout",
            actor_user_id=stored.user_id,
            target_type="refresh_token",
            target_id=str(stored.id),
            ip_address=ip_address,
            user_agent=user_agent,
        )


def create_password_reset_token(user: User) -> str:
    now = utcnow()
    expires = now + timedelta(minutes=settings.password_reset_expire_minutes)
    payload = {
        "sub": str(user.id),
        "type": "password_reset",
        "phash": sha256_hex(user.password_hash)[:16],
        "iss": settings.jwt_issuer,
        "aud": settings.jwt_audience,
        "iat": int(now.timestamp()),
        "exp": int(expires.timestamp()),
    }
    return jwt.encode(payload, settings.secret_key, algorithm=settings.jwt_algorithm)


async def confirm_password_reset(db: AsyncSession, *, token: str, new_password: str) -> User:
    try:
        payload = jwt.decode(
            token,
            settings.secret_key,
            algorithms=[settings.jwt_algorithm],
            audience=settings.jwt_audience,
            issuer=settings.jwt_issuer,
        )
    except jwt.InvalidTokenError as exc:
        raise UnauthorizedError("Invalid or expired reset token", code="invalid_reset_token") from exc

    if payload.get("type") != "password_reset":
        raise UnauthorizedError("Invalid reset token", code="invalid_reset_token")

    try:
        user_id = uuid.UUID(str(payload.get("sub")))
    except (TypeError, ValueError) as exc:
        raise UnauthorizedError("Invalid reset token", code="invalid_reset_token") from exc
    user = await db.get(User, user_id)
    if user is None or not user.is_active:
        raise UnauthorizedError("Invalid reset token", code="invalid_reset_token")
    if payload.get("phash") != sha256_hex(user.password_hash)[:16]:
        raise UnauthorizedError("Reset link already used", code="reset_token_used")

    user.password_hash = hash_password(new_password)

    tokens = await db.execute(select(RefreshToken).where(RefreshToken.user_id == user.id))
    for token_record in tokens.scalars().all():
        if token_record.revoked_at is None:
            token_record.revoked_at = utcnow()

    await audit.record(
        db,
        action="auth.password_reset",
        actor_user_id=user.id,
        target_type="user",
        target_id=str(user.id),
    )
    return user

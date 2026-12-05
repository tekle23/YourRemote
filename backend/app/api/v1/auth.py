"""Authentication REST endpoints."""

from __future__ import annotations

import logging

from fastapi import APIRouter, Depends, Request, status

from app.api.deps import CurrentUser, DbSession, request_context
from app.core.config import settings
from app.core.rate_limit import limit_auth
from app.schemas.auth import (
    AuthResponse,
    LoginRequest,
    LogoutRequest,
    PasswordResetConfirm,
    PasswordResetRequest,
    RefreshRequest,
    RegisterRequest,
    TokenPair,
    UserOut,
)
from app.schemas.common import MessageResponse
from app.services import audit as audit_service
from app.services import auth_service

logger = logging.getLogger(__name__)

router = APIRouter(prefix="/auth", tags=["auth"], dependencies=[Depends(limit_auth)])


@router.post("/register", response_model=AuthResponse, status_code=status.HTTP_201_CREATED)
async def register(payload: RegisterRequest, request: Request, db: DbSession) -> AuthResponse:
    ip, ua = request_context(request)
    user = await auth_service.register_user(
        db,
        email=payload.email,
        password=payload.password,
        full_name=payload.full_name,
        ip_address=ip,
        user_agent=ua,
    )
    tokens = await auth_service.issue_token_pair(db, user=user, ip_address=ip, user_agent=ua)
    return AuthResponse(user=UserOut.model_validate(user), tokens=TokenPair(**tokens))


@router.post("/login", response_model=AuthResponse)
async def login(payload: LoginRequest, request: Request, db: DbSession) -> AuthResponse:
    ip, ua = request_context(request)
    user = await auth_service.authenticate(
        db,
        email=payload.email,
        password=payload.password,
        ip_address=ip,
        user_agent=ua,
    )
    tokens = await auth_service.issue_token_pair(db, user=user, ip_address=ip, user_agent=ua)
    return AuthResponse(user=UserOut.model_validate(user), tokens=TokenPair(**tokens))


@router.post("/refresh", response_model=TokenPair)
async def refresh(payload: RefreshRequest, request: Request, db: DbSession) -> TokenPair:
    ip, ua = request_context(request)
    tokens = await auth_service.rotate_refresh_token(
        db, raw_refresh=payload.refresh_token, ip_address=ip, user_agent=ua
    )
    return TokenPair(**tokens)


@router.post("/logout", response_model=MessageResponse)
async def logout(payload: LogoutRequest, request: Request, db: DbSession) -> MessageResponse:
    ip, ua = request_context(request)
    await auth_service.revoke_refresh_token(
        db, raw_refresh=payload.refresh_token, ip_address=ip, user_agent=ua
    )
    return MessageResponse(message="Logged out")


@router.post("/password-reset/request", status_code=status.HTTP_202_ACCEPTED)
async def request_password_reset(
    payload: PasswordResetRequest, request: Request, db: DbSession
) -> MessageResponse:
    ip, ua = request_context(request)
    from sqlalchemy import select

    from app.models import User

    result = await db.execute(select(User).where(User.email == payload.email.lower().strip()))
    user = result.scalar_one_or_none()
    if user is not None:
        token = auth_service.create_password_reset_token(user)
        reset_url = f"{settings.frontend_url}/reset-password?token={token}"
        # Email delivery is pluggable; in development the link is logged for testing.
        logger.info("Password reset requested for %s: %s", user.email, reset_url)
        await audit_service.record(
            db,
            action="auth.password_reset_requested",
            actor_user_id=user.id,
            target_type="user",
            target_id=str(user.id),
            ip_address=ip,
            user_agent=ua,
        )
    # Always 202 to avoid account enumeration.
    return MessageResponse(message="If the account exists, a reset link has been sent")


@router.post("/password-reset/confirm", response_model=MessageResponse)
async def confirm_password_reset(
    payload: PasswordResetConfirm, request: Request, db: DbSession
) -> MessageResponse:
    ip, ua = request_context(request)
    user = await auth_service.confirm_password_reset(
        db, token=payload.token, new_password=payload.new_password
    )
    await audit_service.record(
        db,
        action="auth.password_reset_confirm",
        actor_user_id=user.id,
        target_type="user",
        target_id=str(user.id),
        ip_address=ip,
        user_agent=ua,
    )
    return MessageResponse(message="Password updated")


@router.get("/me", response_model=UserOut)
async def me(user: CurrentUser) -> UserOut:
    return UserOut.model_validate(user)

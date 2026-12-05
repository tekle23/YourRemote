"""Health and readiness endpoints."""

from __future__ import annotations

from fastapi import APIRouter
from sqlalchemy import text

from app.api.deps import DbSession
from app.core.config import settings
from app.db.base import utcnow

router = APIRouter(tags=["health"])


@router.get("/health")
async def health() -> dict:
    return {
        "status": "ok",
        "service": settings.app_name,
        "environment": settings.environment,
        "time": utcnow().isoformat(),
    }


@router.get("/health/ready")
async def readiness(db: DbSession) -> dict:
    await db.execute(text("SELECT 1"))
    return {"status": "ready"}

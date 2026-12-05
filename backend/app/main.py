"""FastAPI application factory for YourRemote."""

from __future__ import annotations

import logging
from contextlib import asynccontextmanager

from fastapi import FastAPI, Request
from fastapi.middleware.cors import CORSMiddleware

from app.api.v1 import admin, auth, devices, health, sessions, users
from app.core.config import settings
from app.core.errors import RateLimitError, register_exception_handlers
from app.core.rate_limit import api_limiter, client_ip
from app.db.session import init_models
from app.realtime import websocket as signaling
from app.realtime.presence import get_presence_store, shutdown_presence_store

logging.basicConfig(
    level=logging.DEBUG if settings.debug else logging.INFO,
    format="%(asctime)s %(levelname)s %(name)s: %(message)s",
)
logger = logging.getLogger(__name__)


@asynccontextmanager
async def lifespan(_app: FastAPI):
    get_presence_store()
    if settings.auto_create_tables and not settings.is_production:
        await init_models()
    logger.info("YourRemote API started (env=%s)", settings.environment)
    try:
        yield
    finally:
        await shutdown_presence_store()
        logger.info("YourRemote API stopped")


def create_app() -> FastAPI:
    app = FastAPI(
        title=settings.app_name,
        version="0.1.0",
        description="Secure remote desktop platform API and signaling.",
        lifespan=lifespan,
    )

    app.add_middleware(
        CORSMiddleware,
        allow_origins=settings.cors_origins,
        allow_credentials=True,
        allow_methods=["*"],
        allow_headers=["*"],
    )

    @app.middleware("http")
    async def rate_limit_middleware(request: Request, call_next):
        path = request.url.path
        if path.startswith(settings.api_v1_prefix) and not path.startswith(
            f"{settings.api_v1_prefix}/health"
        ):
            try:
                api_limiter.check(client_ip(request))
            except RateLimitError as exc:
                from fastapi.responses import JSONResponse

                return JSONResponse(
                    status_code=exc.status_code,
                    content={"detail": {"code": exc.code, "message": exc.message}},
                )
        return await call_next(request)

    register_exception_handlers(app)

    prefix = settings.api_v1_prefix
    app.include_router(health.router, prefix=prefix)
    app.include_router(auth.router, prefix=prefix)
    app.include_router(users.router, prefix=prefix)
    app.include_router(devices.router, prefix=prefix)
    app.include_router(sessions.router, prefix=prefix)
    app.include_router(admin.router, prefix=prefix)
    app.include_router(signaling.router, prefix=prefix)

    @app.get("/", tags=["meta"])
    async def root() -> dict:
        return {
            "name": settings.app_name,
            "version": "0.1.0",
            "docs": "/docs",
            "api": prefix,
        }

    return app


app = create_app()

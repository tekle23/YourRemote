"""Shared pytest fixtures. Environment is configured before importing the app."""

from __future__ import annotations

import os
import tempfile
import uuid

_TMP = tempfile.mkdtemp(prefix="yourremote-tests-")
_DB_PATH = os.path.join(_TMP, "test.db")

os.environ.update(
    {
        "ENVIRONMENT": "test",
        "DEBUG": "false",
        "DATABASE_URL": f"sqlite+aiosqlite:///{_DB_PATH}",
        "AUTO_CREATE_TABLES": "true",
        "SECRET_KEY": "test-secret-key-that-is-long-enough-for-validation-0000",
        "RATE_LIMIT_AUTH_PER_MINUTE": "10000",
        "RATE_LIMIT_API_PER_MINUTE": "10000",
        "RATE_LIMIT_SESSION_REQUESTS_PER_MINUTE": "10000",
        "REDIS_URL": "",
        "TURN_URL": "",
    }
)

import pytest  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402

from app.main import app  # noqa: E402


@pytest.fixture(scope="session")
def client() -> TestClient:
    with TestClient(app) as test_client:
        yield test_client


def unique_email(prefix: str = "user") -> str:
    return f"{prefix}-{uuid.uuid4().hex[:10]}@example.com"


def register_user(client: TestClient, *, password: str = "S3curePassw0rd!") -> dict:
    email = unique_email()
    response = client.post(
        "/api/v1/auth/register",
        json={"email": email, "password": password, "full_name": "Test User"},
    )
    assert response.status_code == 201, response.text
    data = response.json()
    data["email"] = email
    data["password"] = password
    return data


def auth_headers(tokens: dict) -> dict[str, str]:
    return {"Authorization": f"Bearer {tokens['tokens']['access_token']}"}


def register_device(
    client: TestClient, user: dict, *, name: str = "Test workstation"
) -> dict:
    response = client.post(
        "/api/v1/devices/register",
        json={
            "name": name,
            "platform": "windows",
            "os_version": "Windows 11",
            "app_version": "0.1.0",
        },
        headers=auth_headers(user),
    )
    assert response.status_code == 201, response.text
    return response.json()

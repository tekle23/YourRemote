"""Authentication, refresh rotation and account lifecycle tests."""

from __future__ import annotations

from .conftest import auth_headers, register_user, unique_email


def test_health(client):
    response = client.get("/api/v1/health")
    assert response.status_code == 200
    assert response.json()["status"] == "ok"


def test_register_creates_user_and_tokens(client):
    user = register_user(client)
    assert user["user"]["email"] == user["email"]
    assert user["tokens"]["access_token"]
    assert user["tokens"]["refresh_token"]

    me = client.get("/api/v1/users/me", headers=auth_headers(user))
    assert me.status_code == 200
    assert me.json()["id"] == user["user"]["id"]


def test_duplicate_registration_rejected(client):
    user = register_user(client)
    response = client.post(
        "/api/v1/auth/register",
        json={"email": user["email"], "password": "S3curePassw0rd!", "full_name": "Dup"},
    )
    assert response.status_code == 409
    assert response.json()["detail"]["code"] == "email_taken"


def test_login_and_invalid_password(client):
    user = register_user(client)
    ok = client.post(
        "/api/v1/auth/login",
        json={"email": user["email"], "password": user["password"]},
    )
    assert ok.status_code == 200

    bad = client.post(
        "/api/v1/auth/login",
        json={"email": user["email"], "password": "wrong-password"},
    )
    assert bad.status_code == 401
    assert bad.json()["detail"]["code"] == "invalid_credentials"


def test_refresh_rotation_and_reuse_detection(client):
    user = register_user(client)
    old_refresh = user["tokens"]["refresh_token"]

    rotated = client.post("/api/v1/auth/refresh", json={"refresh_token": old_refresh})
    assert rotated.status_code == 200, rotated.text
    new_refresh = rotated.json()["refresh_token"]
    assert new_refresh != old_refresh

    # Reusing the rotated (revoked) token must fail and revoke the family.
    reuse = client.post("/api/v1/auth/refresh", json={"refresh_token": old_refresh})
    assert reuse.status_code == 401
    assert reuse.json()["detail"]["code"] == "refresh_reuse"

    after = client.post("/api/v1/auth/refresh", json={"refresh_token": new_refresh})
    assert after.status_code == 401


def test_logout_revokes_refresh(client):
    user = register_user(client)
    response = client.post(
        "/api/v1/auth/logout", json={"refresh_token": user["tokens"]["refresh_token"]}
    )
    assert response.status_code == 200
    reused = client.post(
        "/api/v1/auth/refresh", json={"refresh_token": user["tokens"]["refresh_token"]}
    )
    assert reused.status_code == 401


def test_password_reset_flow(client):
    user = register_user(client)

    requested = client.post(
        "/api/v1/auth/password-reset/request", json={"email": user["email"]}
    )
    assert requested.status_code == 202

    # Unknown email is also accepted to prevent enumeration.
    unknown = client.post(
        "/api/v1/auth/password-reset/request",
        json={"email": unique_email("ghost")},
    )
    assert unknown.status_code == 202


def test_access_requires_token(client):
    response = client.get("/api/v1/users/me")
    assert response.status_code == 401

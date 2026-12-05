"""Device registration, presence and revocation tests."""

from __future__ import annotations

from app.core.config import settings
from app.core.ice_servers import build_ice_servers

from .conftest import auth_headers, register_device, register_user


def test_register_device_returns_once_only_token(client):
    user = register_user(client)
    device = register_device(client, user)
    assert len(device["device"]["device_uid"]) == 9
    assert device["device"]["device_uid"].isdigit()
    assert device["device_token"].startswith("yr_dev_")

    listed = client.get("/api/v1/devices", headers=auth_headers(user))
    assert listed.status_code == 200
    items = listed.json()
    assert len(items) == 1
    assert items[0]["device_uid"] == device["device"]["device_uid"]


def test_device_ids_are_unique_across_registrations(client):
    user = register_user(client)
    first = register_device(client, user)
    second = register_device(client, user)
    assert first["device"]["device_uid"] != second["device"]["device_uid"]


def test_device_token_auth_and_heartbeat(client):
    user = register_user(client)
    device = register_device(client, user)
    headers = {"X-Device-Token": device["device_token"]}

    me = client.get("/api/v1/devices/me", headers=headers)
    assert me.status_code == 200
    assert me.json()["device_uid"] == device["device"]["device_uid"]

    heartbeat = client.post(
        f"/api/v1/devices/{device['device']['id']}/heartbeat", headers=headers
    )
    assert heartbeat.status_code == 200
    assert heartbeat.json()["online"] is True

    invalid = client.get("/api/v1/devices/me", headers={"X-Device-Token": "yr_dev_bogus"})
    assert invalid.status_code == 401


def test_device_ownership_is_enforced(client):
    owner = register_user(client)
    stranger = register_user(client)
    device = register_device(client, owner)

    response = client.get(
        f"/api/v1/devices/{device['device']['id']}", headers=auth_headers(stranger)
    )
    assert response.status_code == 403


def test_update_and_revoke_device(client):
    user = register_user(client)
    device = register_device(client, user)
    device_id = device["device"]["id"]

    updated = client.patch(
        f"/api/v1/devices/{device_id}",
        json={"name": "Renamed host", "unattended_enabled": True},
        headers=auth_headers(user),
    )
    assert updated.status_code == 200
    assert updated.json()["name"] == "Renamed host"
    assert updated.json()["unattended_enabled"] is True

    revoked = client.delete(f"/api/v1/devices/{device_id}", headers=auth_headers(user))
    assert revoked.status_code == 200

    # Token no longer works after revocation.
    me = client.get(
        "/api/v1/devices/me", headers={"X-Device-Token": device["device_token"]}
    )
    assert me.status_code == 401


def test_presence_by_uid(client):
    user = register_user(client)
    device = register_device(client, user)
    response = client.get(
        f"/api/v1/devices/presence/{device['device']['device_uid']}",
        headers=auth_headers(user),
    )
    assert response.status_code == 200
    assert response.json()["online"] is False


def test_ice_servers_endpoint_returns_device_scoped_config(client):
    user = register_user(client)
    device = register_device(client, user)

    response = client.get(
        "/api/v1/devices/ice-servers",
        headers={"X-Device-Token": device["device_token"]},
    )

    assert response.status_code == 200
    payload = response.json()
    assert isinstance(payload["ice_servers"], list)
    assert payload["ice_servers"]


def test_dynamic_turn_credentials_are_signed(monkeypatch):
    monkeypatch.setattr(settings, "turn_url", "turn:relay.example.test:3478")
    monkeypatch.setattr(settings, "turn_secret", "test-turn-secret")
    monkeypatch.setattr(settings, "turn_username", None)
    monkeypatch.setattr(settings, "turn_password", None)
    monkeypatch.setattr(settings, "turn_credential_ttl_seconds", 600)

    servers = build_ice_servers("123456789")
    turn = next(server for server in servers if "turn:" in server["urls"][0])

    assert turn["username"].endswith(":123456789")
    assert len(turn["credential"]) > 20
    assert turn["expires_at"] > 0

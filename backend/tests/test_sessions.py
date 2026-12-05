"""Session lifecycle and authorization tests."""

from __future__ import annotations

from .conftest import auth_headers, register_device, register_user


def _setup_two_parties(client):
    host_user = register_user(client)
    controller_user = register_user(client)
    host_device = register_device(client, host_user, name="Host PC")
    controller_device = register_device(client, controller_user, name="Controller PC")
    return host_user, host_device, controller_user, controller_device


def test_session_request_accept_terminate_flow(client):
    host_user, host_device, controller_user, controller_device = _setup_two_parties(client)

    created = client.post(
        "/api/v1/sessions/request",
        json={"target_device_uid": host_device["device"]["device_uid"]},
        headers={
            **auth_headers(controller_user),
            "X-Device-Token": controller_device["device_token"],
        },
    )
    assert created.status_code == 200, created.text
    session = created.json()
    assert session["status"] == "pending"
    assert session["host_device_uid"] == host_device["device"]["device_uid"]

    accepted = client.post(
        f"/api/v1/sessions/{session['id']}/accept",
        json={"permissions": {"view": True, "control": True, "file_transfer": False, "clipboard": False, "audio": False}},
        headers=auth_headers(host_user),
    )
    assert accepted.status_code == 200, accepted.text
    assert accepted.json()["status"] == "accepted"
    assert accepted.json()["permissions"]["control"] is True

    terminated = client.post(
        f"/api/v1/sessions/{session['id']}/terminate",
        json={"reason": "user_hangup"},
        headers=auth_headers(host_user),
    )
    assert terminated.status_code == 200
    assert terminated.json()["status"] == "terminated"

    history = client.get("/api/v1/sessions/history", headers=auth_headers(host_user))
    assert history.status_code == 200
    assert any(item["id"] == session["id"] for item in history.json()["items"])


def test_non_participant_cannot_view_session(client):
    host_user, host_device, controller_user, controller_device = _setup_two_parties(client)
    outsider = register_user(client)

    created = client.post(
        "/api/v1/sessions/request",
        json={"target_device_uid": host_device["device"]["device_uid"]},
        headers={
            **auth_headers(controller_user),
            "X-Device-Token": controller_device["device_token"],
        },
    )
    session_id = created.json()["id"]

    forbidden = client.get(f"/api/v1/sessions/{session_id}", headers=auth_headers(outsider))
    assert forbidden.status_code == 403


def test_controller_cannot_accept_own_request(client):
    host_user, host_device, controller_user, controller_device = _setup_two_parties(client)
    created = client.post(
        "/api/v1/sessions/request",
        json={"target_device_uid": host_device["device"]["device_uid"]},
        headers={
            **auth_headers(controller_user),
            "X-Device-Token": controller_device["device_token"],
        },
    )
    session_id = created.json()["id"]
    response = client.post(
        f"/api/v1/sessions/{session_id}/accept",
        json={},
        headers=auth_headers(controller_user),
    )
    assert response.status_code == 403


def test_cannot_target_same_device(client):
    user = register_user(client)
    device = register_device(client, user)
    response = client.post(
        "/api/v1/sessions/request",
        json={"target_device_uid": device["device"]["device_uid"]},
        headers={
            **auth_headers(user),
            "X-Device-Token": device["device_token"],
        },
    )
    assert response.status_code == 409


def test_missing_device_registration_blocks_session(client):
    user = register_user(client)
    response = client.post(
        "/api/v1/sessions/request",
        json={"target_device_uid": "123456789"},
        headers=auth_headers(user),
    )
    assert response.status_code == 409
    assert response.json()["detail"]["code"] == "no_registered_device"


def test_reject_session(client):
    host_user, host_device, controller_user, controller_device = _setup_two_parties(client)
    created = client.post(
        "/api/v1/sessions/request",
        json={"target_device_uid": host_device["device"]["device_uid"]},
        headers={
            **auth_headers(controller_user),
            "X-Device-Token": controller_device["device_token"],
        },
    )
    session_id = created.json()["id"]

    rejected = client.post(
        f"/api/v1/sessions/{session_id}/reject",
        json={"reason": "user_declined"},
        headers=auth_headers(host_user),
    )
    assert rejected.status_code == 200
    assert rejected.json()["status"] == "rejected"

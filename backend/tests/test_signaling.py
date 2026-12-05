"""WebSocket signaling: authentication, presence and authorized relay."""

from __future__ import annotations

from .conftest import auth_headers, register_device, register_user

WS = "/api/v1/signaling"


def _auth_frame(device: dict) -> dict:
    return {
        "type": "auth",
        "v": 1,
        "device_uid": device["device"]["device_uid"],
        "device_token": device["device_token"],
        "client": {"name": "pytest", "app_version": "0.1.0", "platform": "windows"},
    }


def _drain_until(ws, wanted_type: str, limit: int = 10) -> dict:
    for _ in range(limit):
        message = ws.receive_json()
        if message.get("type") == wanted_type:
            return message
    raise AssertionError(f"Did not receive message of type {wanted_type}")


def test_signaling_auth_presence_and_relay(client):
    host_user = register_user(client)
    controller_user = register_user(client)
    host_device = register_device(client, host_user, name="Host")
    controller_device = register_device(client, controller_user, name="Controller")

    with client.websocket_connect(WS) as ws_host:
        ws_host.send_json(_auth_frame(host_device))
        auth_ok = ws_host.receive_json()
        assert auth_ok["type"] == "auth.ok"
        assert auth_ok["device"]["device_uid"] == host_device["device"]["device_uid"]
        assert "ice_servers" in auth_ok
        _drain_until(ws_host, "presence")

        with client.websocket_connect(WS) as ws_controller:
            ws_controller.send_json(_auth_frame(controller_device))
            controller_auth = ws_controller.receive_json()
            assert controller_auth["type"] == "auth.ok"
            _drain_until(ws_controller, "presence")

            presence = _drain_until(ws_host, "presence")
            assert presence["device_uid"] == controller_device["device"]["device_uid"]
            assert presence["status"] == "online"

            created = client.post(
                "/api/v1/sessions/request",
                json={"target_device_uid": host_device["device"]["device_uid"]},
                headers={
                    **auth_headers(controller_user),
                    "X-Device-Token": controller_device["device_token"],
                },
            )
            assert created.status_code == 200, created.text
            session_id = created.json()["id"]

            request_event = _drain_until(ws_host, "session.request")
            assert request_event["session"]["id"] == session_id

            accepted = client.post(
                f"/api/v1/sessions/{session_id}/accept",
                json={"permissions": {"view": True, "control": True, "file_transfer": False, "clipboard": False, "audio": False}},
                headers=auth_headers(host_user),
            )
            assert accepted.status_code == 200, accepted.text
            _drain_until(ws_host, "session.accepted")
            _drain_until(ws_controller, "session.accepted")

            ws_controller.send_json(
                {
                    "type": "webrtc.offer",
                    "v": 1,
                    "session_id": session_id,
                    "sdp": "v=0\r\no=- 1 1 IN IP4 127.0.0.1\r\n",
                }
            )
            offer = _drain_until(ws_host, "webrtc.offer")
            assert offer["from_device_uid"] == controller_device["device"]["device_uid"]

            ws_host.send_json(
                {
                    "type": "webrtc.answer",
                    "v": 1,
                    "session_id": session_id,
                    "sdp": "v=0\r\no=- 2 2 IN IP4 127.0.0.1\r\n",
                }
            )
            answer = _drain_until(ws_controller, "webrtc.answer")
            assert answer["from_device_uid"] == host_device["device"]["device_uid"]

            ws_controller.send_json({"type": "ping", "v": 1})
            pong = _drain_until(ws_controller, "pong")
            assert pong["type"] == "pong"


def test_signaling_rejects_bad_token(client):
    user = register_user(client)
    device = register_device(client, user)
    with client.websocket_connect(WS) as ws:
        frame = _auth_frame(device)
        frame["device_token"] = "yr_dev_invalid-token-value"
        ws.send_json(frame)
        error = ws.receive_json()
        assert error["type"] == "error"
        assert error["code"] == "auth_failed"


def test_signaling_rejects_unknown_message(client):
    user = register_user(client)
    device = register_device(client, user)
    with client.websocket_connect(WS) as ws:
        ws.send_json(_auth_frame(device))
        assert ws.receive_json()["type"] == "auth.ok"
        ws.send_json({"type": "does.not.exist"})
        error = _drain_until(ws, "error")
        assert error["code"] == "unknown_message_type"

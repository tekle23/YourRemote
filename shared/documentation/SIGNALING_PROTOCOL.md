# Signaling Protocol (v1)

Endpoint: `wss://<host>/api/v1/signaling`

The signaling channel never carries screen pixels or raw input. It carries identity,
presence, session state, and WebRTC negotiation (SDP/ICE). Media and DataChannels are
encrypted end-to-end with DTLS-SRTP/SCTP.

## Transport rules

- One WebSocket per device. A new connection for the same device replaces the old one.
- All frames are UTF-8 JSON objects with a `type` string. Unknown fields are ignored.
- Unknown `type` values receive `error` with code `unknown_message_type` (socket stays open).
- Messages are limited to 256 KiB. SDPs are typically < 16 KiB.
- Authentication must complete within 10 seconds; otherwise the socket closes with 4401.
- Heartbeat: client sends `ping` every 25s; server replies `pong`. Inbound traffic refreshes
  presence TTL. The server closes sockets idle for > 90s.
- Version field `v: 1` is reserved in envelopes; the server currently accepts omitted `v`.

## Authentication

Client → server (first frame):

```json
{
  "type": "auth",
  "v": 1,
  "device_uid": "123456789",
  "device_token": "yr_dev_<43 url-safe chars>",
  "client": { "name": "Workstation", "app_version": "0.1.0", "platform": "windows" }
}
```

Server validates `sha256(device_token)` against `device_credentials`, ensuring credential and
device are not revoked/expired. The device must belong to the user on whose behalf the app
is running (enforced by the credential itself).

Server → client on success:

```json
{
  "type": "auth.ok",
  "v": 1,
  "device": { "id": "<uuid>", "device_uid": "123456789", "name": "Workstation" },
  "ice_servers": [
    { "urls": ["stun:stun.l.google.com:19302"] },
    { "urls": ["turn:relay.example:3478"], "username": "static-user", "credential": "..." }
  ],
  "online_device_uids": ["987654321"],
  "server_time": "2026-01-01T00:00:00Z"
}
```

Failure: `{"type":"error","code":"auth_failed","message":"..."}` then close code 4401.

## Presence

Server broadcasts after auth changes:

```json
{ "type": "presence", "v": 1, "device_uid": "987654321", "status": "online", "last_seen_at": "..." }
```

`status` is `online` or `offline`. Presence is advisory; session authorization is always
re-checked against the database.

## Session lifecycle over signaling

A controller normally creates the session with `POST /api/v1/sessions/request`, which also
notifies the host over this socket. The host may accept/reject via REST or signaling.

### session.request (server → host)

```json
{
  "type": "session.request",
  "v": 1,
  "session": {
    "id": "<uuid>",
    "code": "S-7F2K9Q",
    "requester": { "device_uid": "123456789", "name": "Alice laptop", "user_name": "Alice" },
    "permissions": { "view": true, "control": false, "file_transfer": false, "clipboard": false, "audio": false },
    "requested_at": "2026-01-01T00:00:00Z"
  }
}
```

### session.accept (host → server)

```json
{ "type": "session.accept", "v": 1, "session_id": "<uuid>",
  "permissions": { "view": true, "control": true, "file_transfer": false, "clipboard": false, "audio": false } }
```

Server updates the session, records events, and notifies both peers:

```json
{ "type": "session.accepted", "v": 1, "session_id": "<uuid>",
  "permissions": {...}, "peer_device_uid": "123456789", "expires_at": "..." }
```

### session.reject

```json
{ "type": "session.reject", "v": 1, "session_id": "<uuid>", "reason": "user_declined" }
```

Server events: `session.rejected` to requester, then the session is terminal.

### session.terminate

Either participant:

```json
{ "type": "session.terminate", "v": 1, "session_id": "<uuid>", "reason": "user_hangup" }
```

Server persists termination and relays `session.terminated` to the peer.

### WebRTC offer / answer / ICE

Only the session's host and controller devices may exchange these, and only when the
session status is `accepted` or `active`.

```json
{ "type": "webrtc.offer", "v": 1, "session_id": "<uuid>", "sdp": "v=0\r\n..." }
{ "type": "webrtc.answer", "v": 1, "session_id": "<uuid>", "sdp": "v=0\r\n..." }
{ "type": "webrtc.ice", "v": 1, "session_id": "<uuid>",
  "candidate": { "candidate": "candidate:...", "sdpMid": "0", "sdpMLineIndex": 0 } }
```

Relayed to the other participant with `from_device_uid` added. `webrtc.ice` accepts
`candidate: null` to signal end-of-candidates.

### Control and clipboard (Phase 3/5, gated by permissions)

Reserved shapes enforced only when the matching permission is present in the session
snapshot:

```json
{ "type": "input.event", "v": 1, "session_id": "<uuid>", "event": { "kind": "mouse.move", "x": 0.5, "y": 0.4 } }
{ "type": "clipboard.sync", "v": 1, "session_id": "<uuid>", "direction": "offer", "mime": "text/plain", "data": "..." }
```

The server rejects these with `forbidden` if the permission is absent or the session is not
active. Input events are never logged with content, only counts/kinds.

### Chat (Phase 5)

```json
{ "type": "chat.message", "v": 1, "session_id": "<uuid>", "text": "Hello" }
```

## Error frame

```json
{ "type": "error", "v": 1, "code": "forbidden", "message": "Not a participant in this session",
  "request_type": "webrtc.offer", "request_id": "optional-client-id" }
```

Stable codes: `auth_failed`, `invalid_message`, `unknown_message_type`, `not_found`,
`forbidden`, `invalid_state`, `rate_limited`, `internal_error`.

## Server implementation notes

- Each inbound message is validated with Pydantic models
  (`backend/app/schemas/signaling.py`) before any database access.
- Session lookup re-verifies that the authenticated device is the host or controller.
- Relay is one-to-one; broadcast is never used for session payloads.
- All state transitions call `SessionService` and write `session_events` + `audit_logs`.
- Presence and connection registry are backed by Redis in multi-node deployments. The
  `ConnectionManager` remains node-local for socket fan-out; a Redis pub/sub bridge is the
  Phase 4 scaling step.

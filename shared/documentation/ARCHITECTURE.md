# YourRemote Architecture

> Status: Phase 1 foundation plus Windows capture, H.264 encoding, WebRTC host streaming,
> and controller video rendering are implemented. Mouse and virtual-key input injection is
> implemented behind session permission and a host opt-in switch. Scancode input, live
> reconnect, and multi-process validation remain; their boundaries are defined below.

## 1. Product boundaries

YourRemote is an explicitly authorized remote-support and remote-access product. It is
designed around visible sessions, host consent, revocable unattended access, and auditability.
It deliberately excludes hidden access, stealth persistence, credential theft, and security
control bypasses.

Primary target: Windows 10/11 x64. The code separates platform-specific code behind Rust
traits so Linux and macOS engines can be added without changing API or signaling contracts.

## 2. Logical topology

```
                         ┌────────────────────────────────────────────┐
                         │                YourRemote Cloud            │
                         │                                            │
  ┌──────────────┐       │  ┌─────────────┐   ┌───────────────────┐   │
  │ Desktop      │ HTTPS │  │ FastAPI API │──▶│ PostgreSQL        │   │
  │ Client A     │◀─────▶│  │ + Signaling │   │ (system of record)│   │
  │ (host)       │  WSS  │  └──────┬──────┘   └───────────────────┘   │
  └──────┬───────┘       │         │                                  │
         │               │         ▼                                  │
         │  WebRTC       │  ┌─────────────┐   ┌───────────────────┐   │
         │  DTLS-SRTP    │  │ Redis       │   │ Nginx (TLS/WSS)   │   │
         │  (P2P/relay)  │  │ presence,   │   └───────────────────┘   │
         │               │  │ sessions    │                           │
         │               │  └─────────────┘                           │
         │               │  ┌─────────────┐                           │
         │               │  │ coturn TURN │                           │
         │               │  └──────┬──────┘                           │
         │               └─────────┼──────────────────────────────────┘
         │                         │ relay (fallback)
  ┌──────▼───────┐                 │
  │ Desktop      │◀────────────────┘
  │ Client B     │
  │ (controller) │
  └──────────────┘
```

- **Media and control never traverse the REST API.** WebRTC carries media (DTLS-SRTP) and
  DataChannels (SCTP/DTLS) directly or through TURN. The API and signaling channel are used
  for identity, authorization, discovery, SDP/ICE exchange, presence, and audit only.
- **Endpoints:** a desktop application is a *device*. A user owns devices. Sessions are
  requested between a controller device and a host device.

## 3. Components

### 3.1 Desktop client (`apps/desktop`)

| Layer | Technology | Responsibility |
|---|---|---|
| Shell | Tauri 2 | Native window, secure OS integration, IPC |
| Core | Rust | Device identity, secure token storage, capture, encode, input, transport |
| UI | React 19 + TypeScript | Dashboard, session UI, settings, diagnostics |
| State | Zustand + TanStack Query | Local UI state, server cache |
| Styling | Tailwind CSS 4 + shadcn-style primitives | Themes, components |

Key Rust commands already exposed:

- `get_device_identity` — generates/persists an Ed25519 keypair and reports the public key
  and SHA-256 fingerprint. The private key is stored in the app data directory with
  owner-only access (Windows ACLs) and is never exposed through IPC.
- `get_system_info` — platform, OS version, hostname, app version.
- `secure_store_set` / `secure_store_get` / `secure_store_delete` — refresh-token storage
  backed by the Windows Credential Manager (via `keyring`).
- `engine_monitors` — enumerate displays with virtual-desktop bounds and primary flag.
- Settings stores a preferred display ID for new sessions. Hosts can also switch the active
  stream between enumerated displays; capture, encoder dimensions, keyframe, and remote pointer
  mapping follow the selected monitor.
- `capture_probe` — capture a BGRA frame from a display, convert it to NV12/I420, and
  return the selected backend, timing, size, and SHA-256 diagnostics. Raw pixels are never
  sent over IPC.
- `encoder_probe` — capture a display, convert it to NV12, run a short H.264 encode through
  the selected Media Foundation transform, and return backend, timing, frame/keyframe, and
  SHA-256 diagnostics. Encoded bytes are not exposed as a playable stream over IPC.
- `webrtc_start_host` — accept a full SDP offer, create the H.264 WebRTC track, wait for ICE
  gathering, start the capture/encode pipeline after the peer connects, and return the full
  SDP answer.
- `webrtc_close_host` — stop the capture pipeline and close the host peer connection for a
  session.

Engine modules (Phase 2 in progress, behind traits):

```rust
trait ScreenCapture {
    fn monitors(&self) -> Result<Vec<MonitorInfo>, EngineError>;
    fn capture(&mut self, monitor_id: Option<usize>) -> Result<BgraFrame, EngineError>;
}
```

- `engine::capture` — `ScreenCapture` with a Windows GDI backend
  (`EnumDisplayMonitors` + `BitBlt` + `GetDIBits`).
- `engine::dxgi` — DXGI Desktop Duplication backend (`AcquireNextFrame` → staging texture
  → mapped BGRA rows) created for the adapter/output that owns the target `HMONITOR`.
- `engine::windows` — `WindowsCapturer` facade that prefers DXGI and automatically falls
  back to GDI, plus `capture_probe` diagnostics and the capture Tauri commands.
- `engine::frame` — BGRA8888 to NV12 and I420 using BT.601 limited range, handling row
  stride and odd dimensions, with unit tests.
- `engine::encoder` — `VideoEncoder`/`EncoderConfig`/`EncodedFrame`, Annex B and AVCC
  keyframe detection, and a Windows `MediaFoundationEncoder` that probes hardware H.264
  MFTs first and falls back to the Microsoft software MFT. The `H264Encoder` facade uses
  Media Foundation when configured and falls back to the bundled `OpenH264Encoder` source
  build otherwise. `encoder_probe` drives the full capture → NV12 → H.264 path for
  diagnostics.
- `engine::transport` — WebRTC host transport using `webrtc-rs` with an injected runtime,
  full SDP offer/answer, ICE servers from signaling, an H.264 RTP track, and
  AVCC-to-Annex-B normalization. Capture starts after the peer connects; frames flow through
  a bounded channel to the track sample writer. Session peer connections are tracked by
  `HostSessions`.
- Frontend `signaling` dispatches `webrtc.offer` / `webrtc.answer` / `webrtc.ice` messages
  through a pending-capable event bus. `SessionPage` exchanges SDP and trickled ICE candidates,
  then renders the remote video track in the webview. The host forwards offers to
  `webrtc_start_host` and sends the resulting answer.

The host adapts its encoder bitrate from receiver-reported packet loss and RTT, within a
500 kbps to 6 Mbps range. The controller can restart ICE after a connection failure, with
bounded retries. The host requests a fresh H.264 keyframe after reconnection; live reconnect
and end-to-end multi-process loopback validation remain.

### 3.2 Backend API (`backend/`)

FastAPI application, async SQLAlchemy 2, psycopg 3, Alembic, Pydantic v2.

```
backend/app/
├── main.py             application factory, middleware, lifespan
├── core/               configuration, security primitives, rate limiting, errors
├── db/                 engine/session, declarative base, naming conventions
├── models/             SQLAlchemy models (UUID PKs, UTC timestamps)
├── schemas/            Pydantic request/response and signaling contracts
├── api/v1/             REST routers (auth, users, devices, sessions, admin, health)
├── realtime/           WebSocket endpoint, connection manager, presence store
├── services/           auth, devices, sessions, audit, password reset
└── scripts/            admin bootstrap
```

Conventions:

- UUIDv4 primary keys; human-facing device IDs are random 9-digit numbers with a unique
  constraint and are **not** used for authentication.
- All secrets/tokens are stored only as SHA-256 hashes (opaque device tokens, refresh
  tokens, reset tokens). Passwords use Argon2id.
- Access JWTs are short-lived (15 min), signed HS256 today with an `alg` allow-list and
  required claims; the verification layer is isolated so RS256/JWKS can replace it.
- Every privileged action emits an `audit_logs` row.
- Errors use a stable `{ "detail": { "code": "...", "message": "..." } }` shape for 4xx/5xx
  produced by application code.

### 3.3 Signaling (`realtime/`)

WebSocket endpoint `GET /api/v1/signaling` (upgrade). Authentication is the first frame:
`{"type":"auth","device_token":"...","device_uid":"..."}`. The server:

1. Hashes and looks up the device credential (not revoked, not expired).
2. Rejects revoked/disabled devices.
3. Registers the connection and presence (Redis TTL, in-memory fallback for single-node dev).
4. Sends `auth.ok` with device state and STUN/TURN configuration.
5. Broadcasts `presence` updates to connected devices.
6. Relays only *authorized* session messages between the two devices of a session.
7. Persists session events for audit.

Full message contract: [SIGNALING_PROTOCOL.md](./SIGNALING_PROTOCOL.md).

### 3.4 Presence store

`PresenceStore` interface:

- `mark_online(device_id)`, `touch(device_id)`, `mark_offline(device_id)`, `is_online`, `online_ids`.
- Redis implementation stores `presence:device:<uuid>` with a TTL and a sorted set for
  sweeps. The in-memory implementation is used when `REDIS_URL` is unset. This keeps a
  single-process dev environment dependency-free without changing the API.
- Presence is advisory; authorization always checks the database.

### 3.5 TURN / STUN

- STUN: public STUN is acceptable for development. Production should run coturn with both
  STUN and TURN enabled.
- TURN: `coturn` with `use-auth-secret` (time-limited credentials) is supported. When
  `TURN_SECRET` is configured, the API signs device-scoped credentials and exposes them
  through authentication and the `/devices/ice-servers` refresh endpoint.
- Relay limits: bandwidth/user quotas, denied private ranges (`no-multicast-peers`,
  `denied-peer-ip` for loopback/RFC1918 unless explicitly needed), TLS on 5349.

### 3.6 Database

See `backend/app/models` and `backend/alembic/versions`. Tables: users, organizations,
organization_members, devices, device_credentials, device_permissions, remote_sessions,
session_participants, session_events, file_transfers, subscriptions, audit_logs,
refresh_tokens. The initial migration is the authoritative schema.

## 4. Authentication and authorization

### 4.1 User session

- `POST /auth/register` — creates user + personal organization + owner membership.
- `POST /auth/login` — Argon2id verify, returns access token and rotating refresh token.
  Refresh token is sha256-hashed in `refresh_tokens` with `family_id`, IP and user agent.
- `POST /auth/refresh` — rotation. Reuse of a revoked token revokes the entire family and
  records an audit event (defense against token theft/replay).
- `POST /auth/logout` — revokes the supplied refresh token.
- Password reset is stateless and expiring; token validity is bound to the current password
  hash so a successful reset invalidates older reset links. Email delivery is a pluggable
  notifier (Phase 2 integration); in development the link is written to logs.

### 4.2 Device authentication

- A user registers a device while authenticated. The server generates a 9-digit public
  device ID and a 256-bit opaque device token, returning the token **once**.
- Only `sha256(token)` is persisted (`device_credentials`).
- Device endpoints and the signaling WebSocket require the device token. Revoking a device
  revokes all credentials and disconnects its socket.
- The Ed25519 keypair is used for future end-to-end attestation / signed signaling and
  DataChannel authentication. Phase 1 stores the public key and fingerprint.

### 4.3 Session authorization

- A controller requests a session by public device ID.
- Host must accept, unless an explicit unattended policy grants the requesting user access.
- Permissions (view, control, file transfer, clipboard, audio) are snapshotted on the
  session and enforced when relaying control/file/clipboard messages.
- Every state transition is recorded in `session_events` and `audit_logs`.

## 5. Threat model highlights

| Threat | Mitigation |
|---|---|
| Token theft at rest | Refresh/device/reset tokens stored hashed; OS keyring on client |
| Refresh replay | Rotation + family revocation + audit |
| Brute force | Argon2id, per-IP rate limits, stable error messages |
| Device ID enumeration | IDs are not credentials; sessions require consent/policy |
| Signaling spoofing | First-frame device-token auth; relay checks session participation |
| Media interception | WebRTC DTLS-SRTP; TURN relays ciphertext only |
| Unauthorized file/clipboard | Explicit per-session permissions, enforced server-side |
| Hidden access | Visible tray/window indicators; no stealth mode; unattended is opt-in and revocable |
| Injection | Parameterized SQLAlchemy queries, Pydantic validation, no dynamic SQL |
| Secret leakage | Env-only secrets, non-root containers, redacted logging, dependency scanning |

## 6. Extension points

1. **Codec abstraction**: `VideoEncoder` factory keyed by capability (`h264/hardware`, `h264/software`, later `av1`).
2. **Capture abstraction**: `ScreenCapture` per OS, monitor enumeration first-class.
3. **Transport**: negotiation stays identical when direct P2P upgrades to TURN or a future
   self-hosted relay.
4. **Auth**: JWT verification isolated; can move to asymmetric keys/JWKS for multi-region.
5. **Signaling**: versioned envelope (`v: 1`) with unknown-type tolerance for forward compatibility.
6. **Billing**: `subscriptions` table and plan string are intentionally provider-agnostic.

## 7. Key decisions and trade-offs

| Decision | Rationale | Trade-off |
|---|---|---|
| WebRTC for media + data | mature NAT traversal, encryption, congestion control | larger client surface; Tauri/WebView integration work |
| Rust capture + encode, React UI | native performance with fast iteration UI | two languages, IPC boundary |
| Device token + Ed25519 identity | portable, auditable, no user password on host | key storage must be protected (keyring/DPAPI) |
| Postgres as truth, Redis as cache | durability with low-latency presence | Redis optional in dev |
| Hashed opaque device tokens | simple, revocable, no JWT key sprawl | lookup by hash requires index (present) |
| In-memory presence fallback | zero-dependency dev | single-node only; Redis required for scale |

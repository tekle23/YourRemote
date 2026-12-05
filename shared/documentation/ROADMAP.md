# YourRemote Development Roadmap

Each phase ends with tests, fixes, doc updates, and a written status report. A feature is
"done" only when implemented, exercised, and documented.

## Phase 1 — Foundation (current)

- [x] Monorepo, architecture, protocol and security docs
- [x] FastAPI app factory, config, error envelope, rate limits
- [x] PostgreSQL models + Alembic initial migration (13 domain tables)
- [x] Argon2id auth, access JWT, rotating refresh tokens with family revocation
- [x] Password reset architecture (expiring, hash-bound, pluggable delivery)
- [x] Device registration, per-device opaque credentials, revocation
- [x] Presence (Redis + in-memory fallback), heartbeat
- [x] Session request / accept / reject / terminate / history, participants, events
- [x] WebSocket signaling with device-token auth and authorized relay (SDP/ICE)
- [x] Audit logging and admin read APIs
- [x] Tauri 2 shell, Ed25519 device identity, OS keyring token storage
- [x] React dashboard: auth, device ID, presence, connect, history, address book, settings, themes
- [x] Admin portal: login, overview, users, devices, sessions
- [x] Docker Compose: Postgres, Redis, API, Nginx, coturn
- [x] CI workflow and developer scripts

Exit criteria: integration tests pass; frontend builds; Rust compiles; compose config valid;
two devices can register, come online, request/accept a session, and exchange SDP/ICE
messages through the signaling server.

### Phase 1 verification (2026-12-02)

| Check | Command | Result |
|---|---|---|
| Backend lint | `ruff check app tests` | Pass (0 findings) |
| Backend tests | `pytest -q` | Pass (23 tests, incl. two-device signaling relay) |
| Frontend types | `npm run typecheck` | Pass (desktop + admin) |
| Frontend build | `npm run build` | Pass (desktop + admin Vite bundles) |
| Rust shell | `cargo check` | Pass (Tauri 2, keyring, Ed25519) |
| Windows installer | `npm run tauri:build` | `YourRemote_0.1.0_x64-setup.exe` (1.26 MiB, NSIS) |
| Live API smoke | uvicorn + health/register/device | Pass (`/api/v1/health`, `/health/ready`, device token issued) |
| Capture conversions | `cargo test` | 7 pass (BGRA→NV12/I420, stride, odd sizes) |
| Live GDI capture | `cargo test captures_primary_monitor -- --ignored` | Pass (real desktop frame captured) |
| Live DXGI capture | `cargo test engine::dxgi::tests::captures_primary_monitor -- --ignored` | Pass (1920x1080 BGRA frame via Desktop Duplication) |
| Bundled app launch | release `yourremote-desktop.exe` | Process stays alive; installer rebuilt |
| Compose model | `docker compose config` | Valid |

Remaining environment gaps: the local Docker daemon was not running during verification, so
PostgreSQL/coturn containers were not started; SQLite (`aiosqlite`) covers automated tests.
A live two-machine screen session is Phase 2+ deliverable.

## Phase 2 — Screen sharing (Windows)

1. `windows` crate capture via DXGI Desktop Duplication, fallback GDI for older systems.
2. Frame pipeline: BGRA -> limited-range NV12 / I420 conversion in Rust; ring buffer.
3. H.264 encoding: Media Foundation hardware encoder first, `openh264` software fallback.
4. WebRTC client integration in Rust (`webrtc-rs`) behind a `Transport` trait; SDP/ICE via
   existing signaling.
5. Render remote track in the React session window (focused `<video>` surface in webview or
   native overlay if decode performance requires it).
6. Adaptive bitrate/frame rate based on TWCC/REMB and decoder feedback; keyframe on loss.
7. Reconnect flow: ICE restart, session resume token, UI states.
8. Tests: synthetic frame pipeline unit tests; two-process loopback session test.

### Phase 2 progress (2026-12-02)

- [x] Monitor enumeration (`EnumDisplayMonitors`) and primary-monitor selection
- [x] Windows GDI capture backend (`BitBlt` + `GetDIBits`) producing top-down BGRA frames
- [x] BGRA to NV12/I420 conversion (BT.601 limited range, stride + odd-size handling)
- [x] Capture diagnostics in Settings with in-app probe (timing, checksum, luma mean)
- [x] Rust unit tests for conversions plus interactive GDI and DXGI capture tests
- [x] DXGI Desktop Duplication backend (staging-texture readback) with automatic GDI fallback
- [x] DXGI change detection (dirty rects / move rects), cursor composition, and frame pacing
- [x] DXGI move-rect buffer sizing and masked-color cursor hardening
- [x] Media Foundation H.264 encoder (hardware MFT first, Microsoft software MFT fallback),
      keyframe detection, synthetic/live encoder probes
- [x] OpenH264 software fallback when Media Foundation cannot provide a usable encoder
- [x] Native WebRTC host transport: full SDP offer/answer, H.264 RTP track, ICE-gathering
      completion, AVCC-to-Annex-B normalization, and capture tied to peer connection state
- [x] Controller remote video rendering in `SessionPage` with role-aware host/controller
      signaling flow and full-SDP negotiation
- [x] Trickle ICE for controller and native host over signaling
- [x] Adaptive bitrate from receiver-reported packet loss and RTT
- [ ] Exercise bounded ICE restart recovery and complete end-to-end two-process loopback validation

## Phase 3 — Input control

1. `SendInput` mouse and virtual-key injection with captured-monitor to virtual-desktop mapping (implemented; manual validation remains).
2. Modifier state tracking and Unicode input via `KEYEVENTF_UNICODE` (implemented); scancode fallback remains.
3. Session control permission enforced by signaling and a host-side permission check (implemented).
4. Monitor listing, preferred stream selection, and in-session display switching are implemented; live validation remains.
5. Visible host control indicator and pause switch (implemented; manual validation remains).
6. Input mapping tests and manual cross-machine validation matrix.

## Phase 4 — Internet connectivity

1. Deploy coturn with TLS, time-limited credentials (`use-auth-secret`).
2. STUN/TURN credential endpoint and ICE server refresh.
3. NAT traversal matrix (symmetric NAT, CGNAT, corporate firewalls).
4. Relay fallback, quality telemetry, connection diagnostics page.
5. Load/soak tests; relay bandwidth quotas.

### Phase 4 progress

- [x] Coturn secret-based credential configuration in Docker Compose
- [x] Device-scoped TURN credential generation and refresh endpoint
- [x] Desktop ICE credential refresh before expiry
- [ ] TURN TLS deployment and live NAT traversal matrix

## Phase 5 — Advanced

- File transfer over DataChannel (chunking, resume, checksum, quotas).
- Clipboard synchronization (text first, opt-in, per-session permission).
- Session chat, multi-monitor polish, unattended access policies with expiry/PIN.
- Address book / saved devices / organization sharing.
- Session recording (explicit consent), watermarks.

## Phase 6 — Production

- Admin portal expansion (org management, subscription management, server settings).
- Observability: structured logs, metrics, traces, alerting dashboards.
- Secrets management, key rotation, penetration test, dependency scanning.
- Windows installer (MSI/NSIS), signing, auto-update with signed manifests.
- HA API, Redis failover, Postgres backups/PITR, TURN regional fleet.

## Known risks

| Risk | Impact | Mitigation | Phase |
|---|---|---|---|
| Tauri WebView video decode limits | poor remote FPS | native decode path / dedicated surface | 2 |
| Media Foundation encoder variability | capture failures | capability probe + software fallback | 2 |
| NAT/firewall diversity | failed connections | TURN everywhere, diagnostics | 4 |
| Key storage on Windows | identity theft | Credential Manager/DPAPI, ACLs, code signing | 1/6 |
| Single-node presence fallback | stale online state | Redis required in prod; TTL + sweeps | 1/4 |
| WebSocket scale | connection limits | sticky sessions → Redis pub/sub fan-out | 4 |
| Refresh token theft | account takeover | rotation + family revocation + step-up auth | ongoing |
| CPU cost of software H.264 | high load | hardware encode, dynamic resolution | 2 |

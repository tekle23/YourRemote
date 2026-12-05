# REST API (v1)

Interactive OpenAPI docs are served at `/docs` (development) and `/redoc`. The source of
truth is the FastAPI routers and Pydantic schemas. All timestamps are RFC 3339 UTC.

Base path: `/api/v1`

## Authentication

| Method | Path | Auth | Description |
|---|---|---|---|
| POST | `/auth/register` | — | Create user + personal organization |
| POST | `/auth/login` | — | Issue access + refresh tokens |
| POST | `/auth/refresh` | refresh token | Rotate refresh token |
| POST | `/auth/logout` | refresh token | Revoke refresh token |
| POST | `/auth/password-reset/request` | — | Request reset link (always 202) |
| POST | `/auth/password-reset/confirm` | reset token | Set a new password |
| GET | `/users/me` | access | Current profile |
| PATCH | `/users/me` | access | Update display name |

Refresh token transport: JSON body for desktop, optionally the `yr_refresh` HttpOnly cookie
when `COOKIE_REFRESH=true` is used by future browser flows.

## Devices

| Method | Path | Auth | Description |
|---|---|---|---|
| POST | `/devices/register` | access | Register this installation; returns device token once |
| GET | `/devices` | access | List owned devices with presence |
| GET | `/devices/{device_id}` | access | Device detail |
| PATCH | `/devices/{device_id}` | access | Rename / toggle unattended access |
| DELETE | `/devices/{device_id}` | access | Revoke device + credentials |
| POST | `/devices/{device_id}/heartbeat` | device token | Refresh presence |
| GET | `/devices/me` | device token | Current device identity |
| GET | `/devices/ice-servers` | device token | Refresh STUN/TURN configuration and time-limited TURN credentials |
| GET | `/devices/presence/{device_uid}` | access | Online status for a public ID |

## Sessions

| Method | Path | Auth | Description |
|---|---|---|---|
| POST | `/sessions/request` | access | Create pending session by target device UID |
| GET | `/sessions/{session_id}` | access | Session detail (participants only) |
| POST | `/sessions/{session_id}/accept` | access/device | Accept with permissions |
| POST | `/sessions/{session_id}/reject` | access/device | Reject |
| POST | `/sessions/{session_id}/terminate` | access/device | End session |
| GET | `/sessions/history` | access | Paginated history |
| GET | `/sessions/{session_id}/events` | access | Audit trail for session |

## Health

| Method | Path | Auth | Description |
|---|---|---|---|
| GET | `/health` | — | Liveness probe (excluded from rate limiting) |
| GET | `/health/ready` | — | Readiness probe; verifies the database connection |

## Signaling

`GET /api/v1/signaling` (WebSocket upgrade). See `SIGNALING_PROTOCOL.md`.

## Admin

Requires `is_superuser`.

| Method | Path | Description |
|---|---|---|
| GET | `/admin/overview` | Counts and live session summary |
| GET | `/admin/users` | User list |
| GET | `/admin/devices` | Device list |
| GET | `/admin/sessions` | Session list |
| PATCH | `/admin/users/{id}` | Activate/deactivate, toggle superuser |

## Errors

Application errors use:

```json
{ "detail": { "code": "invalid_credentials", "message": "Invalid email or password" } }
```

Validation errors keep FastAPI's standard `detail` array under HTTP 422.

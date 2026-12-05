# Security Notes

## Principles

- **Explicit authorization.** Interactive sessions require host consent unless a user-specific,
  revocable unattended policy exists. Every session is visible to the host.
- **No hidden access.** No stealth processes, no concealment, no persistence bypasses.
- **Least privilege.** Device tokens can signal and participate in authorized sessions only.
  Media/input/file/clipboard require per-session permission snapshots.
- **Defense in depth.** TLS/WSS in transit, DTLS-SRTP for WebRTC, Argon2id at rest for
  passwords, SHA-256 hashes for bearer secrets.
- **Auditability.** Login, device lifecycle, session transitions, and admin reads are logged.

## Token storage

| Secret | Where | Protection |
|---|---|---|
| Password | Postgres | Argon2id, per-hash salt, tuned parameters |
| Access JWT | Client memory | 15 min TTL, not persisted |
| Refresh token | Windows Credential Manager / browser storage in web preview | hashed in DB, rotating, revocable |
| Device token | Windows Credential Manager | hashed in DB, revocable per device |
| Ed25519 private key | App data dir | owner-only ACL, never sent over IPC |
| TURN credential | Env / future time-limited API | short TTL in production |
| Server secrets | Env / secret manager | never committed, rotate on exposure |

## Production hardening checklist

- [ ] `SECRET_KEY` is 64+ random bytes, injected by a secret manager, rotated with dual-key JWKS.
- [ ] TLS 1.2+ only, HSTS, secure cookies for any browser flows, strict CORS allow-list.
- [ ] Nginx rate limits + API per-IP limits; auth endpoints additionally rate limited.
- [ ] Postgres: non-superuser app role, TLS, backups, PITR, restricted network.
- [ ] Redis: requirepass/TLS, bound to private network.
- [ ] coturn: `use-auth-secret`, TLS cert, no multicast, denied private peer ranges, quotas.
- [ ] Container images pinned, non-root, read-only root FS, resource limits.
- [ ] Dependency scanning (pip-audit, npm audit, cargo audit) and image scanning in CI.
- [ ] Structured logs with secret redaction; audit log retention policy.
- [ ] Windows code signing, installer integrity, signed auto-update manifests.
- [ ] Penetration test covering signaling authorization, session hijack, IDOR, token replay.

## Responsible disclosure

This project intentionally omits any functionality enabling covert monitoring. Deployments
must display session indicators and honor consent and revocation. Operators are responsible
for lawful use and applicable privacy law.

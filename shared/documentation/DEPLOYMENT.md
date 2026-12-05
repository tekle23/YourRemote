# VPS Deployment

This guide covers a Linux VPS deployment of the YourRemote API and admin portal with Docker
Compose, HTTPS, and an optional GitHub Actions deployment pipeline. The Windows desktop
application is built and distributed separately.

## Current repository status

The existing [CI workflow](../../.github/workflows/ci.yml) runs backend checks, frontend
typechecks/builds, and a Rust check. It does **not** build or publish container images and does
not deploy to a VPS. The current [Compose file](../../docker-compose.yml) builds images locally
and publishes database, Redis, API, and admin ports, so it must be hardened before production
use.

## 1. Prepare the VPS

Use a supported Linux server with Docker Engine and the Docker Compose plugin. Point a DNS
`A` record, such as `remote.example.com`, to the server's public IP. Keep SSH available only
to trusted administrators.

Create a non-root deployment account. Do not expose the Docker remote API on TCP port 2375.
Membership in the `docker` group grants root-equivalent access, so limit SSH keys and access
to this account.

Clone the repository to a stable location such as `/srv/yourremote`, then create the server's
private environment file:

```sh
cd /srv/yourremote
cp .env.example .env
chmod 600 .env
nano .env
```

Set production values; do not keep example credentials:

```dotenv
ENVIRONMENT=production
DEBUG=false
SECRET_KEY=<unique-random-secret-at-least-32-characters>
PUBLIC_BASE_URL=https://remote.example.com
FRONTEND_URL=https://remote.example.com
CORS_ORIGINS=["http://tauri.localhost","tauri://localhost","https://tauri.localhost"]

POSTGRES_USER=yourremote
POSTGRES_PASSWORD=<unique-url-safe-random-password>
POSTGRES_DB=yourremote
ADMIN_EMAIL=<your-admin-email>
ADMIN_PASSWORD=<unique-strong-password>

# Optional TURN; see the TURN section below.
TURN_URL=turn:turn.example.com:3478
TURN_SECRET=<same-secret-configured-for-coturn>
TURN_USERNAME=
TURN_PASSWORD=
```

Generate secrets on the VPS (for example, `openssl rand -hex 32`). Keep `.env` out of Git and
back it up securely. The Compose file supplies the container database and Redis URLs; use
matching database settings in `.env`.

Include the exact WebView origin for each client platform. Windows Tauri uses
`http://tauri.localhost`; missing it causes the browser's CORS preflight to fail before login
or registration reaches the API. Add `http://localhost:1420` only if you also use the Vite
development client.

## 2. Harden Compose and enable HTTPS

Before starting the production stack, edit the Compose port mappings:

- Remove published ports for PostgreSQL and Redis. Containers can reach them over the private
  Compose network.
- Remove the API's published port when using the included admin Nginx as the reverse proxy.
- Bind the admin web port only to loopback: `127.0.0.1:8080:80`.

The included admin Nginx serves the admin app and proxies `/api/` (including signaling
WebSockets) to the API service on the private Compose network. Install Caddy on the VPS and
proxy the public hostname to the loopback-bound admin port:

```caddyfile
remote.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

Caddy obtains and renews HTTPS certificates automatically when DNS points to the VPS and
ports 80/443 are reachable. Restrict the public firewall to SSH from trusted addresses, TCP
80/443, and any TURN ports you intentionally enable. Do not rely only on UFW to block
published Docker ports.

Start and inspect the stack:

```sh
docker compose config
docker compose up -d --build
docker compose ps
docker compose logs --tail=100 api
curl -fsS https://remote.example.com/api/v1/health
```

The API container runs Alembic migrations before starting. Back up PostgreSQL before deploying
schema changes. Persistent database data is stored in the `postgres-data` volume; configure
regular off-server backups before relying on the VPS for production data.

Create the initial admin account using the repository's bootstrap script after the API is
running:

```sh
docker compose exec api python -m app.scripts.create_admin
```

## 3. Optional TURN relay

For reliable connections through restrictive NATs, configure coturn and point `TURN_URL` at
its public hostname. The backend and coturn must use the same `TURN_SECRET`. The Compose TURN
service uses host networking; allow UDP 3478 and the configured UDP relay range
(49160-49200 by default) in both the VPS firewall and provider firewall.

The current TURN Compose service does not configure TLS certificates/listeners. Do not treat
it as a production TURN-over-TLS deployment without adding certificate configuration and
testing it from external networks. The API and admin portal should still be served over HTTPS.

## 4. GitHub Actions CI/CD

For automated deployment, use GitHub-hosted runners: test first, build immutable images, push
them to GHCR, then SSH to the VPS to pull and restart. Do not deploy from pull requests.

### Prepare the server for image pulls

Create a production Compose configuration that uses GHCR image references for `api` and
`admin`, for example:

```yaml
services:
  api:
    image: ghcr.io/<owner>/yourremote-api:${IMAGE_TAG}
    # Keep runtime env, healthcheck, dependencies, and migration command.
    # Do not include a build: section in the production configuration.
  admin:
    image: ghcr.io/<owner>/yourremote-admin:${IMAGE_TAG}
```

The GitHub workflow must build and push both images with the commit SHA as the tag. Grant its
image-publishing job only the required `contents: read` and `packages: write` permissions.
For private packages, configure a read-only GHCR credential on the VPS (`read:packages` only);
never put that credential in the image or commit it to the repository.

Keep the server's `.env` and Compose files in `/srv/yourremote`. The deployment command should
run from that directory and use the exact image tag published by the successful build:

```sh
IMAGE_TAG=<commit-sha> docker compose -f docker-compose.prod.yml pull
IMAGE_TAG=<commit-sha> docker compose -f docker-compose.prod.yml up -d --remove-orphans
docker compose -f docker-compose.prod.yml ps
```

The production workflow should:

1. Run after the existing backend, frontend, and Rust checks pass.
2. Build/push API and admin images to GHCR, tagged with the commit SHA.
3. Deploy only the protected `main` branch (or a release tag), never untrusted PR code.
4. SSH to the VPS and run the pull/up/health-check steps above.
5. Use a GitHub `production` environment with required reviewers if deployments need approval.

Configure GitHub Actions secrets such as `VPS_HOST`, `VPS_USER`, `VPS_SSH_PRIVATE_KEY`, and
`VPS_KNOWN_HOSTS`. Verify and pin the VPS SSH host key out of band. Do not fetch and blindly
trust a new host key on every workflow run. Restrict the deploy key to the deployment account;
avoid granting broad server access. Keep the prior SHA-tagged images so rollback is simply
redeploying the previous known-good tag.

The repository does not yet include this GHCR build/deploy workflow or a production Compose
file. Add and test those before expecting a push to `main` to deploy automatically.

## 5. Desktop client

The VPS hosts the API/admin services; it does not host the Windows desktop executable. The
desktop production build uses the public API origin configured in
`apps/desktop/.env.production`. On the Windows build machine:

```powershell
npm ci
npm run tauri:build
```

For a different server, override `VITE_API_URL` in the build environment before running the
build.

Distribute the generated NSIS installer through a trusted channel. Alternatively, users can
set the same HTTPS origin in **Settings → Server URL**. Windows code signing and installer
distribution are separate release steps.

## Operations checklist

- [ ] HTTPS health check succeeds at `/api/v1/health`.
- [ ] PostgreSQL and Redis have no public port mappings.
- [ ] Production secrets are strong, private, backed up, and not in Git.
- [ ] Database backups and restore procedure have been tested.
- [ ] Firewall exposes only required services and TURN relay ports.
- [ ] Deployment rolls back to a known-good image tag.
- [ ] Desktop client points to the public HTTPS origin.
- [ ] TURN has been tested from external networks if remote sessions require relay.

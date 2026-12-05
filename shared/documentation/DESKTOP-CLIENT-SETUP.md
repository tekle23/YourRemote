# Connect the Desktop Client to YourRemote

The production API is available at:

```text
https://yourremote.semenaworq.com
```

The API health endpoint was reachable and returned `status: ok` during preparation of this
guide. The desktop client connects to the HTTPS origin above; do not append `/api/v1` or
`/signaling`.

## Recommended: build a client for the production server

The desktop app's development default is local, while production builds use the deployed
server URL configured in `apps/desktop/.env.production`. Build a Windows installer so users
can reach the login screen immediately:

```powershell
cd D:\mirror
npm ci
npm run tauri:build
```

Find the generated NSIS installer under:

```text
apps\desktop\src-tauri\target\release\bundle\nsis\
```

Copy the installer to the Windows computers that will connect to the service, run it, and
launch **YourRemote**. Sign in with an existing account or create an account if registration
is enabled on your server. Keep the installer private if it contains organization-specific
configuration.

## Set the server URL in an already-connected app

If the app can currently sign in, open **Settings → Connection → Server URL**, enter:

```text
https://yourremote.semenaworq.com
```

Select **Save & reconnect**. The app reloads and reconnects using the new address. Use the
origin only: no trailing `/api/v1`.

If an existing installer still points to `127.0.0.1:8000`, it may be unable to sign in and
reach Settings. Build and install a fresh client as shown above.

## Connect two computers

1. Install the production-configured client on both computers.
2. Sign in on each using accounts registered with the same YourRemote server.
3. Confirm both devices appear online in the dashboard.
4. Start a connection to the target device and accept the incoming request on that computer.

Each device must be online and connected to the same server. Only grant control or unattended
access when intended.

## Troubleshooting

- **Cannot reach the server:** Open
  `https://yourremote.semenaworq.com/api/v1/health` in a browser. A healthy response contains
  `"status":"ok"`. If it fails, check VPS health, DNS, and HTTPS before troubleshooting the app.
- **Registration/login says the server is unreachable although health works:** Check the
  production `CORS_ORIGINS` setting. Windows Tauri requires `http://tauri.localhost`; after
  changing the VPS `.env`, recreate the API container so it loads the new setting.
- **Still using localhost:** Ensure the installer was freshly built after setting
  `apps/desktop/.env.production`. If you previously saved a different Server URL in the app,
  that saved value may override the build default; update it in Settings when you can sign in.
- **Login works, but device is offline:** Check that the server's `/api/v1/signaling` WebSocket
  upgrade is supported by the reverse proxy and that outbound HTTPS/WSS is allowed on the
  computer's network.
- **Connection request works, but screen connection fails:** This can indicate a NAT/firewall
  issue. Verify coturn configuration and test with both devices on different networks.
- **TLS/certificate error:** Check that the certificate for the domain is valid and trusted by
  Windows.

import { useEffect, useState, type FormEvent } from "react";
import { useNavigate } from "react-router-dom";
import {
  Cpu,
  KeyRound,
  LogOut,
  Monitor,
  MonitorSmartphone,
  Palette,
  ScanLine,
  Server,
  ShieldAlert,
  UserRound,
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { apiRequest, getApiBase, setApiBase } from "@/lib/api";
import { signaling } from "@/lib/signaling";
import {
  captureProbe,
  encoderProbe,
  getMonitors,
  getPreferredMonitorId,
  isTauri,
  setPreferredMonitorId,
} from "@/lib/tauri";
import { useAuthStore } from "@/stores/auth";
import { useDeviceStore } from "@/stores/device";
import { useUiStore } from "@/stores/ui";
import type { CaptureProbe, EncoderProbe, MonitorInfo, User } from "@/types";

export function SettingsPage() {
  const navigate = useNavigate();
  const user = useAuthStore((s) => s.user);
  const setUser = useAuthStore((s) => s.setUser);
  const logout = useAuthStore((s) => s.logout);
  const device = useDeviceStore((s) => s.device);
  const identity = useDeviceStore((s) => s.identity);
  const connection = useDeviceStore((s) => s.connection);
  const setUnattended = useDeviceStore((s) => s.setUnattended);
  const revoke = useDeviceStore((s) => s.revoke);
  const load = useDeviceStore((s) => s.load);
  const theme = useUiStore((s) => s.theme);
  const setTheme = useUiStore((s) => s.setTheme);

  const [fullName, setFullName] = useState(user?.full_name ?? "");
  const [profileMessage, setProfileMessage] = useState<string | null>(null);
  const [apiBase, setApiBaseState] = useState(getApiBase());
  const [apiMessage, setApiMessage] = useState<string | null>(null);
  const [monitors, setMonitors] = useState<MonitorInfo[]>([]);
  const [preferredMonitorId, setPreferredMonitor] = useState<number | undefined>(
    getPreferredMonitorId,
  );
  const [probe, setProbe] = useState<CaptureProbe | null>(null);
  const [captureBusy, setCaptureBusy] = useState(false);
  const [captureError, setCaptureError] = useState<string | null>(null);
  const [encoderResult, setEncoderResult] = useState<EncoderProbe | null>(null);
  const [encoderBusy, setEncoderBusy] = useState(false);
  const [encoderError, setEncoderError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    getMonitors()
      .then((found) => {
        if (active) {
          setMonitors(found);
          const preferred = getPreferredMonitorId();
          const selected = found.some((monitor) => monitor.id === preferred)
            ? preferred
            : found.find((monitor) => monitor.primary)?.id ?? found[0]?.id;
          setPreferredMonitor(selected);
          setPreferredMonitorId(selected);
        }
      })
      .catch(() => {
        if (active) setMonitors([]);
      });
    return () => {
      active = false;
    };
  }, []);

  async function runCaptureProbe(monitorId?: number) {
    setCaptureBusy(true);
    setCaptureError(null);
    try {
      const result = await captureProbe(monitorId);
      if (!result) {
        setCaptureError("Capture diagnostics require the desktop application.");
      } else {
        setProbe(result);
      }
    } catch (error) {
      setCaptureError(error instanceof Error ? error.message : "Capture probe failed.");
    } finally {
      setCaptureBusy(false);
    }
  }

  async function runEncoderProbe(monitorId?: number) {
    setEncoderBusy(true);
    setEncoderError(null);
    try {
      const result = await encoderProbe(monitorId);
      if (!result) {
        setEncoderError("Encoder diagnostics require the desktop application.");
      } else {
        setEncoderResult(result);
      }
    } catch (error) {
      setEncoderError(error instanceof Error ? error.message : "Encoder probe failed.");
    } finally {
      setEncoderBusy(false);
    }
  }

  async function saveProfile(event: FormEvent) {
    event.preventDefault();
    try {
      const updated = await apiRequest<User>("/api/v1/users/me", {
        method: "PATCH",
        body: { full_name: fullName.trim() },
      });
      setUser(updated);
      setProfileMessage("Profile updated.");
    } catch (error) {
      setProfileMessage(error instanceof Error ? error.message : "Could not update profile.");
    }
  }

  function saveApiBase(event: FormEvent) {
    event.preventDefault();
    setApiBase(apiBase);
    signaling.disconnect();
    setApiMessage("API address saved. Reconnecting…");
    setTimeout(() => window.location.reload(), 600);
  }

  async function revokeDevice() {
    if (!device) return;
    if (
      !window.confirm(
        "Revoke this device? Its credentials will stop working immediately and a new identity will be created.",
      )
    ) {
      return;
    }
    await revoke();
    await load();
  }

  async function signOut() {
    signaling.disconnect();
    await logout();
    navigate("/login", { replace: true });
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-xl font-semibold tracking-tight">Settings</h1>
        <p className="text-sm text-muted-foreground">
          Manage your profile, this device identity, and connection preferences.
        </p>
      </div>

      <div className="grid gap-4 lg:grid-cols-2">
        <Card>
          <CardHeader>
            <CardTitle className="flex items-center gap-2">
              <UserRound className="h-4 w-4" /> Profile
            </CardTitle>
            <CardDescription>{user?.email}</CardDescription>
          </CardHeader>
          <CardContent className="pt-4">
            <form onSubmit={saveProfile} className="space-y-3">
              <div className="space-y-1.5">
                <Label htmlFor="full-name">Display name</Label>
                <Input
                  id="full-name"
                  value={fullName}
                  onChange={(event) => setFullName(event.target.value)}
                />
              </div>
              <Button type="submit" size="sm">
                Save profile
              </Button>
              {profileMessage && (
                <p className="text-xs text-muted-foreground">{profileMessage}</p>
              )}
            </form>
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardTitle className="flex items-center gap-2">
              <MonitorSmartphone className="h-4 w-4" /> This device
            </CardTitle>
            <CardDescription>
              {device?.name ?? "No device registered"} ·{" "}
              <span className="font-mono">{device?.device_uid ?? "—"}</span>
            </CardDescription>
          </CardHeader>
          <CardContent className="space-y-4 pt-4">
            <div className="flex items-center justify-between rounded-lg border border-border bg-background/40 p-3">
              <div className="text-xs">
                <div className="font-medium">Unattended access</div>
                <div className="text-muted-foreground">
                  Allow explicitly authorized accounts to connect without approval.
                </div>
              </div>
              <Switch
                checked={device?.unattended_enabled ?? false}
                onCheckedChange={(checked) => void setUnattended(checked)}
                disabled={!device}
                label="Toggle unattended access"
              />
            </div>

            <div className="rounded-lg border border-border bg-background/40 p-3 text-xs">
              <div className="flex items-center gap-2 font-medium">
                <KeyRound className="h-3.5 w-3.5" /> Device key
              </div>
              <p className="mt-1 break-all font-mono text-[10px] text-muted-foreground">
                {identity?.fingerprint ?? "Generating Ed25519 identity…"}
              </p>
              <div className="mt-2 flex items-center gap-2">
                <Badge tone={connection === "online" ? "success" : "neutral"} dot>
                  {connection === "online" ? "Signal connected" : "Signal offline"}
                </Badge>
                <Badge tone="neutral">ed25519</Badge>
              </div>
            </div>

            <Button variant="danger" size="sm" onClick={revokeDevice} disabled={!device}>
              <ShieldAlert className="h-4 w-4" />
              Revoke this device
            </Button>
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardTitle className="flex items-center gap-2">
              <Palette className="h-4 w-4" /> Appearance
            </CardTitle>
            <CardDescription>Choose a light or dark interface.</CardDescription>
          </CardHeader>
          <CardContent className="flex gap-2 pt-4">
            <Button
              variant={theme === "light" ? "primary" : "outline"}
              size="sm"
              onClick={() => setTheme("light")}
            >
              Light
            </Button>
            <Button
              variant={theme === "dark" ? "primary" : "outline"}
              size="sm"
              onClick={() => setTheme("dark")}
            >
              Dark
            </Button>
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardTitle className="flex items-center gap-2">
              <Server className="h-4 w-4" /> Connection
            </CardTitle>
            <CardDescription>API and signaling server address.</CardDescription>
          </CardHeader>
          <CardContent className="pt-4">
            <form onSubmit={saveApiBase} className="space-y-3">
              <div className="space-y-1.5">
                <Label htmlFor="api-base">Server URL</Label>
                <Input
                  id="api-base"
                  value={apiBase}
                  onChange={(event) => setApiBaseState(event.target.value)}
                  placeholder="https://api.yourremote.example"
                  className="font-mono text-xs"
                />
              </div>
              <Button type="submit" size="sm" variant="outline">
                Save &amp; reconnect
              </Button>
              {apiMessage && <p className="text-xs text-muted-foreground">{apiMessage}</p>}
            </form>
          </CardContent>
        </Card>
      </div>

      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-2">
            <Monitor className="h-4 w-4" /> Screen capture
          </CardTitle>
          <CardDescription>
            Phase 2 capture and encoding foundation: enumerate displays, probe BGRA capture
            through the YUV 4:2:0 pipeline, and run a short H.264 encode.
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-3 pt-4">
          <div className="max-w-md space-y-1.5">
            <Label htmlFor="stream-monitor">Display shared in new sessions</Label>
            <select
              id="stream-monitor"
              className="h-9 w-full rounded-md border border-input bg-background px-3 text-sm"
              value={preferredMonitorId === undefined ? "" : String(preferredMonitorId)}
              onChange={(event) => {
                const selected = event.target.value === "" ? undefined : Number(event.target.value);
                setPreferredMonitor(selected);
                setPreferredMonitorId(selected);
              }}
              disabled={monitors.length === 0}
            >
              {monitors.map((monitor) => (
                <option key={monitor.id} value={monitor.id}>
                  {monitor.name || `Display ${monitor.id}`}
                  {monitor.primary ? " (Primary)" : ""} · {monitor.width}×{monitor.height}
                </option>
              ))}
            </select>
            <p className="text-xs text-muted-foreground">
              This display is shared when the host starts a new remote session.
            </p>
          </div>
          {!isTauri() && (
            <p className="text-xs text-muted-foreground">
              Running in browser preview. Open the desktop application to probe native capture.
            </p>
          )}
          {isTauri() && monitors.length === 0 && !captureError && (
            <p className="text-xs text-muted-foreground">No displays reported yet.</p>
          )}
          <div className="space-y-2">
            {monitors.map((monitor) => (
              <div
                key={monitor.id}
                className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border bg-background/40 p-3 text-xs"
              >
                <div>
                  <div className="flex items-center gap-2 font-medium">
                    {monitor.name || "Display"}
                    {monitor.primary && <Badge tone="success">Primary</Badge>}
                  </div>
                  <div className="text-muted-foreground">
                    {monitor.width}×{monitor.height} at ({monitor.x}, {monitor.y})
                  </div>
                </div>
                <div className="flex items-center gap-2">
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={captureBusy || encoderBusy}
                    onClick={() => void runCaptureProbe(monitor.id)}
                  >
                    <ScanLine className="h-3.5 w-3.5" /> Probe
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={captureBusy || encoderBusy}
                    onClick={() => void runEncoderProbe(monitor.id)}
                  >
                    <Cpu className="h-3.5 w-3.5" /> Encode
                  </Button>
                </div>
              </div>
            ))}
          </div>
          {captureError && <p className="text-xs text-danger">{captureError}</p>}
          {encoderError && <p className="text-xs text-danger">{encoderError}</p>}
          {probe && (
            <div className="rounded-lg border border-border bg-background/40 p-3 text-xs">
              <div className="flex items-center gap-2 font-medium">
                <ScanLine className="h-3.5 w-3.5" /> Probe result
              </div>
              <dl className="mt-2 grid grid-cols-2 gap-x-4 gap-y-1 text-muted-foreground sm:grid-cols-3">
                <div>
                  <dt className="text-[10px] uppercase tracking-wide">Backend</dt>
                  <dd className="text-foreground uppercase">{probe.backend}</dd>
                </div>
                <div>
                  <dt className="text-[10px] uppercase tracking-wide">Resolution</dt>
                  <dd className="text-foreground">
                    {probe.width}×{probe.height}
                  </dd>
                </div>
                <div>
                  <dt className="text-[10px] uppercase tracking-wide">Capture</dt>
                  <dd className="text-foreground">{probe.captureMs} ms</dd>
                </div>
                <div>
                  <dt className="text-[10px] uppercase tracking-wide">YUV convert</dt>
                  <dd className="text-foreground">{probe.convertMs} ms</dd>
                </div>
                <div>
                  <dt className="text-[10px] uppercase tracking-wide">BGRA bytes</dt>
                  <dd className="text-foreground">{probe.bytes.toLocaleString()}</dd>
                </div>
                <div>
                  <dt className="text-[10px] uppercase tracking-wide">NV12 bytes</dt>
                  <dd className="text-foreground">{probe.nv12Bytes.toLocaleString()}</dd>
                </div>
                <div>
                  <dt className="text-[10px] uppercase tracking-wide">Non-black</dt>
                  <dd className="text-foreground">
                    {(probe.nonBlackRatio * 100).toFixed(1)}%
                  </dd>
                </div>
                <div>
                  <dt className="text-[10px] uppercase tracking-wide">Luma mean</dt>
                  <dd className="text-foreground">{probe.lumaMean.toFixed(1)}</dd>
                </div>
                <div>
                  <dt className="text-[10px] uppercase tracking-wide">Dirty rects</dt>
                  <dd className="text-foreground">{probe.dirtyRects}</dd>
                </div>
                <div>
                  <dt className="text-[10px] uppercase tracking-wide">Move rects</dt>
                  <dd className="text-foreground">{probe.moves}</dd>
                </div>
                <div>
                  <dt className="text-[10px] uppercase tracking-wide">Cursor</dt>
                  <dd className="text-foreground">
                    {probe.pointerVisible
                      ? probe.cursorComposited
                        ? "composited"
                        : "visible"
                      : "hidden"}
                  </dd>
                </div>
              </dl>
              <p className="mt-2 break-all font-mono text-[10px] text-muted-foreground">
                sha256 {probe.checksum.slice(0, 32)}…
              </p>
            </div>
          )}
          {encoderResult && (
            <div className="rounded-lg border border-border bg-background/40 p-3 text-xs">
              <div className="flex items-center gap-2 font-medium">
                <Cpu className="h-3.5 w-3.5" /> H.264 encoder result
              </div>
              <dl className="mt-2 grid grid-cols-2 gap-x-4 gap-y-1 text-muted-foreground sm:grid-cols-3">
                <div>
                  <dt className="text-[10px] uppercase tracking-wide">Backend</dt>
                  <dd className="text-foreground uppercase">{encoderResult.backend}</dd>
                </div>
                <div>
                  <dt className="text-[10px] uppercase tracking-wide">Resolution</dt>
                  <dd className="text-foreground">
                    {encoderResult.width}×{encoderResult.height} @ {encoderResult.fps} fps
                  </dd>
                </div>
                <div>
                  <dt className="text-[10px] uppercase tracking-wide">Bitrate</dt>
                  <dd className="text-foreground">
                    {(encoderResult.bitrateBps / 1_000_000).toFixed(1)} Mbps
                  </dd>
                </div>
                <div>
                  <dt className="text-[10px] uppercase tracking-wide">Encode time</dt>
                  <dd className="text-foreground">{encoderResult.encodeMs} ms</dd>
                </div>
                <div>
                  <dt className="text-[10px] uppercase tracking-wide">Frames out</dt>
                  <dd className="text-foreground">
                    {encoderResult.framesEmitted}/{encoderResult.framesSubmitted}
                  </dd>
                </div>
                <div>
                  <dt className="text-[10px] uppercase tracking-wide">Encoded bytes</dt>
                  <dd className="text-foreground">
                    {encoderResult.encodedBytes.toLocaleString()}
                  </dd>
                </div>
                <div>
                  <dt className="text-[10px] uppercase tracking-wide">Keyframes</dt>
                  <dd className="text-foreground">
                    {encoderResult.keyframes} ({(encoderResult.keyframeRatio * 100).toFixed(0)}%)
                  </dd>
                </div>
                <div>
                  <dt className="text-[10px] uppercase tracking-wide">Input NV12</dt>
                  <dd className="text-foreground">
                    {encoderResult.inputBytes.toLocaleString()} B
                  </dd>
                </div>
                <div>
                  <dt className="text-[10px] uppercase tracking-wide">Timestamps</dt>
                  <dd className="text-foreground">
                    {encoderResult.firstTimestampMs ?? "—"}–{encoderResult.lastTimestampMs ?? "—"} ms
                  </dd>
                </div>
              </dl>
              <p className="mt-2 break-all font-mono text-[10px] text-muted-foreground">
                sha256 {encoderResult.checksum.slice(0, 32)}…
              </p>
            </div>
          )}
        </CardContent>
      </Card>

      <Card>
        <CardContent className="flex items-center justify-between p-5">
          <div className="text-sm">
            <div className="font-medium">Sign out</div>
            <div className="text-xs text-muted-foreground">
              This removes the refresh token from secure storage on this computer.
            </div>
          </div>
          <Button variant="outline" onClick={signOut}>
            <LogOut className="h-4 w-4" />
            Sign out
          </Button>
        </CardContent>
      </Card>
    </div>
  );
}

import { useEffect, useState, type FormEvent } from "react";
import { useNavigate } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import {
  ArrowRight,
  BookUser,
  Check,
  Clock,
  Copy,
  Laptop,
  MonitorSmartphone,
  ShieldCheck,
  Star,
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Spinner } from "@/components/ui/spinner";
import { apiRequest } from "@/lib/api";
import { formatRelative } from "@/lib/utils";
import { useDeviceStore } from "@/stores/device";
import { useSessionStore } from "@/stores/session";
import { useAddressBook } from "@/stores/addressBook";
import type { Device, RemoteSession, SessionHistory } from "@/types";

const statusTone: Record<string, "success" | "warning" | "danger" | "neutral" | "primary"> = {
  pending: "warning",
  accepted: "primary",
  active: "success",
  rejected: "danger",
  terminated: "neutral",
  expired: "neutral",
};

export function DashboardPage() {
  const navigate = useNavigate();
  const device = useDeviceStore((s) => s.device);
  const deviceToken = useDeviceStore((s) => s.deviceToken);
  const connection = useDeviceStore((s) => s.connection);
  const isOnline = useDeviceStore((s) => s.isOnline);
  const active = useSessionStore((s) => s.active);
  const setActive = useSessionStore((s) => s.setActive);
  const setStatus = useSessionStore((s) => s.setStatus);
  const saved = useAddressBook((s) => s.items);
  const addSaved = useAddressBook((s) => s.add);

  const [target, setTarget] = useState("");
  const [copied, setCopied] = useState(false);
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState<string | null>(null);

  const devicesQuery = useQuery({
    queryKey: ["devices"],
    queryFn: () => apiRequest<Device[]>("/api/v1/devices"),
  });

  const historyQuery = useQuery({
    queryKey: ["sessions", "recent"],
    queryFn: () => apiRequest<SessionHistory>("/api/v1/sessions/history?limit=6"),
  });

  useEffect(() => {
    if (active && (active.status === "accepted" || active.status === "active")) {
      navigate("/session");
    }
  }, [active, navigate]);

  async function copyId() {
    if (!device) return;
    try {
      await navigator.clipboard.writeText(device.device_uid);
      setCopied(true);
      setTimeout(() => setCopied(false), 1600);
    } catch {
      /* clipboard may be unavailable in preview */
    }
  }

  async function connect(event: FormEvent) {
    event.preventDefault();
    setFeedback(null);
    const uid = target.trim();
    if (!/^\d{9}$/.test(uid)) {
      setFeedback("Enter the 9-digit device ID of the computer you want to reach.");
      return;
    }
    if (uid === device?.device_uid) {
      setFeedback("That is this computer. Enter a different device ID.");
      return;
    }
    setBusy(true);
    try {
      const session = await apiRequest<RemoteSession>("/api/v1/sessions/request", {
        method: "POST",
        body: { target_device_uid: uid },
        deviceToken: deviceToken ?? undefined,
      });
      if (session.status === "accepted") {
        setActive(session);
        navigate("/session");
      } else {
        setStatus(`Connection request sent to ${uid}. Waiting for the host to accept.`);
        setFeedback(
          `Request sent to ${uid}. The person at that computer must accept before the session starts.`,
        );
        if (!saved.some((item) => item.uid === uid)) {
          addSaved(uid, `Device ${uid}`);
        }
      }
      void historyQuery.refetch();
    } catch (error) {
      setFeedback(error instanceof Error ? error.message : "Could not send the request.");
    } finally {
      setBusy(false);
    }
  }

  const onlineCount = (devicesQuery.data ?? []).filter((item) => item.online).length;

  return (
    <div className="space-y-6">
      <div className="flex flex-col justify-between gap-3 sm:flex-row sm:items-end">
        <div>
          <h1 className="text-xl font-semibold tracking-tight">Dashboard</h1>
          <p className="text-sm text-muted-foreground">
            Share this device ID to receive help, or connect to one of your trusted devices.
          </p>
        </div>
        <Badge tone={connection === "online" ? "success" : "neutral"} dot>
          {connection === "online" ? "Ready for connections" : "Not connected to signaling"}
        </Badge>
      </div>

      <div className="grid gap-4 lg:grid-cols-3">
        <Card className="lg:col-span-2">
          <CardHeader>
            <CardDescription>Your device ID</CardDescription>
            <CardTitle className="text-base">This computer</CardTitle>
          </CardHeader>
          <CardContent>
            <div className="flex flex-col gap-4 rounded-xl border border-border bg-background/60 p-4 sm:flex-row sm:items-center sm:justify-between">
              <div>
                <div className="font-mono text-3xl font-semibold tracking-[0.18em]">
                  {device?.device_uid ?? "·········"}
                </div>
                <div className="mt-1 flex items-center gap-2 text-xs text-muted-foreground">
                  <Laptop className="h-3.5 w-3.5" />
                  {device?.name ?? "Preparing device…"}
                  {device?.unattended_enabled && (
                    <Badge tone="primary" className="ml-1">
                      Unattended on
                    </Badge>
                  )}
                </div>
              </div>
              <div className="flex gap-2">
                <Button variant="outline" onClick={copyId} disabled={!device}>
                  {copied ? <Check className="h-4 w-4" /> : <Copy className="h-4 w-4" />}
                  {copied ? "Copied" : "Copy"}
                </Button>
                <Button variant="ghost" onClick={() => navigate("/settings")}>
                  Settings
                </Button>
              </div>
            </div>

            <form onSubmit={connect} className="mt-5 space-y-2">
              <label htmlFor="target" className="text-xs font-medium text-muted-foreground">
                Remote device ID
              </label>
              <div className="flex flex-col gap-2 sm:flex-row">
                <Input
                  id="target"
                  inputMode="numeric"
                  maxLength={9}
                  value={target}
                  onChange={(event) => setTarget(event.target.value.replace(/\D/g, ""))}
                  placeholder="Enter 9-digit device ID"
                  className="font-mono tracking-widest"
                />
                <Button type="submit" disabled={busy || target.length !== 9} className="sm:w-36">
                  {busy ? <Spinner /> : <ArrowRight className="h-4 w-4" />}
                  Connect
                </Button>
              </div>
              {feedback && (
                <p className="text-xs text-muted-foreground" role="status">
                  {feedback}
                </p>
              )}
            </form>
          </CardContent>
        </Card>

        <div className="grid gap-4">
          <Card>
            <CardContent className="flex items-center justify-between p-5">
              <div>
                <div className="text-xs text-muted-foreground">Your devices online</div>
                <div className="mt-1 text-2xl font-semibold">
                  {onlineCount}
                  <span className="text-sm font-normal text-muted-foreground">
                    {" "}
                    / {(devicesQuery.data ?? []).length}
                  </span>
                </div>
              </div>
              <MonitorSmartphone className="h-8 w-8 text-primary/70" />
            </CardContent>
          </Card>
          <Card>
            <CardContent className="flex items-center justify-between p-5">
              <div>
                <div className="text-xs text-muted-foreground">Recent sessions</div>
                <div className="mt-1 text-2xl font-semibold">
                  {historyQuery.data?.total ?? 0}
                </div>
              </div>
              <Clock className="h-8 w-8 text-primary/70" />
            </CardContent>
          </Card>
          <Card className="border-primary/20 bg-primary/5">
            <CardContent className="p-5 text-xs text-muted-foreground">
              <div className="flex items-center gap-2 font-medium text-foreground">
                <ShieldCheck className="h-4 w-4 text-primary" />
                Consent-first by design
              </div>
              <p className="mt-2">
                Incoming connections always ask for approval unless you explicitly enable
                unattended access for a trusted account.
              </p>
            </CardContent>
          </Card>
        </div>
      </div>

      <div className="grid gap-4 lg:grid-cols-2">
        <Card>
          <CardHeader className="flex-row items-center justify-between">
            <div>
              <CardTitle>Recent connections</CardTitle>
              <CardDescription>Latest session requests and outcomes</CardDescription>
            </div>
            <Button variant="ghost" size="sm" onClick={() => navigate("/history")}>
              View all
            </Button>
          </CardHeader>
          <CardContent className="space-y-2 pt-3">
            {historyQuery.isLoading && <div className="text-xs text-muted-foreground">Loading…</div>}
            {!historyQuery.isLoading && (historyQuery.data?.items.length ?? 0) === 0 && (
              <div className="rounded-lg border border-dashed border-border p-6 text-center text-xs text-muted-foreground">
                No sessions yet. Connect to a trusted device to get started.
              </div>
            )}
            {historyQuery.data?.items.map((session) => (
              <div
                key={session.id}
                className="flex items-center justify-between rounded-lg border border-border bg-background/40 px-3 py-2"
              >
                <div className="min-w-0">
                  <div className="truncate text-xs font-medium">
                    {session.target_name || session.host_device_uid || "Remote device"}
                  </div>
                  <div className="text-[11px] text-muted-foreground">
                    {formatRelative(session.requested_at)} · {session.code}
                  </div>
                </div>
                <Badge tone={statusTone[session.status] ?? "neutral"}>{session.status}</Badge>
              </div>
            ))}
          </CardContent>
        </Card>

        <Card>
          <CardHeader className="flex-row items-center justify-between">
            <div>
              <CardTitle>Saved devices</CardTitle>
              <CardDescription>Your address book for quick access</CardDescription>
            </div>
            <Button variant="ghost" size="sm" onClick={() => navigate("/address-book")}>
              Manage
            </Button>
          </CardHeader>
          <CardContent className="space-y-2 pt-3">
            {saved.length === 0 && (
              <div className="rounded-lg border border-dashed border-border p-6 text-center text-xs text-muted-foreground">
                <BookUser className="mx-auto mb-2 h-5 w-5" />
                Save devices you connect to often.
              </div>
            )}
            {saved.slice(0, 5).map((item) => (
              <div
                key={item.uid}
                className="flex items-center justify-between rounded-lg border border-border bg-background/40 px-3 py-2"
              >
                <div className="min-w-0">
                  <div className="flex items-center gap-1.5 truncate text-xs font-medium">
                    <Star className="h-3 w-3 text-warning" />
                    {item.name}
                  </div>
                  <div className="font-mono text-[11px] text-muted-foreground">{item.uid}</div>
                </div>
                <Badge tone={isOnline(item.uid) ? "success" : "neutral"} dot>
                  {isOnline(item.uid) ? "Online" : "Offline"}
                </Badge>
              </div>
            ))}
          </CardContent>
        </Card>
      </div>
    </div>
  );
}

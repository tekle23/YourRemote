import { useState } from "react";
import { useNavigate } from "react-router-dom";
import { ShieldCheck, ShieldX } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Spinner } from "@/components/ui/spinner";
import { apiRequest } from "@/lib/api";
import { useSessionStore } from "@/stores/session";
import type { RemoteSession } from "@/types";

export function IncomingRequestDialog() {
  const incoming = useSessionStore((s) => s.incoming);
  const setIncoming = useSessionStore((s) => s.setIncoming);
  const setActive = useSessionStore((s) => s.setActive);
  const setStatus = useSessionStore((s) => s.setStatus);
  const navigate = useNavigate();
  const [busy, setBusy] = useState(false);

  if (!incoming) return null;

  async function accept() {
    if (!incoming) return;
    setBusy(true);
    try {
      const session = await apiRequest<RemoteSession>(
        `/api/v1/sessions/${incoming.id}/accept`,
        {
          method: "POST",
          body: {
            permissions: {
              view: true,
              control: true,
              file_transfer: false,
              clipboard: false,
              audio: false,
            },
          },
        },
      );
      setActive(session);
      setIncoming(null);
      setStatus("Session accepted — connecting the remote screen.");
      navigate("/session");
    } catch (error) {
      setStatus(error instanceof Error ? error.message : "Could not accept the session");
    } finally {
      setBusy(false);
    }
  }

  async function reject() {
    if (!incoming) return;
    setBusy(true);
    try {
      await apiRequest(`/api/v1/sessions/${incoming.id}/reject`, {
        method: "POST",
        body: { reason: "user_declined" },
      });
      setIncoming(null);
    } catch (error) {
      setStatus(error instanceof Error ? error.message : "Could not reject the session");
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4 backdrop-blur-sm">
      <div className="w-full max-w-md animate-fade-in rounded-2xl border border-border bg-card p-6 shadow-xl">
        <div className="flex items-center justify-between">
          <Badge tone="warning" dot>
            Incoming connection
          </Badge>
          <span className="font-mono text-xs text-muted-foreground">{incoming.code}</span>
        </div>
        <h2 className="mt-4 text-lg font-semibold">
          {incoming.requester.user_name || "A YourRemote user"} wants to connect
        </h2>
        <p className="mt-1 text-sm text-muted-foreground">
          {incoming.requester.name || "Unknown device"} ·{" "}
          <span className="font-mono">{incoming.requester.device_uid ?? "—"}</span>
        </p>

        <div className="mt-4 space-y-2 rounded-xl border border-border bg-background/60 p-3 text-xs">
          <div className="flex items-center justify-between">
            <span className="text-muted-foreground">View screen</span>
            <Badge tone="success">Allowed</Badge>
          </div>
          <div className="flex items-center justify-between">
            <span className="text-muted-foreground">Control keyboard &amp; mouse</span>
            <Badge tone="success">Allowed</Badge>
          </div>
          <div className="flex items-center justify-between">
            <span className="text-muted-foreground">File transfer / clipboard</span>
            <Badge tone="neutral">Off</Badge>
          </div>
        </div>

        <p className="mt-3 text-[11px] text-muted-foreground">
          Only accept connections from people you trust. You can end the session at any time.
        </p>

        <div className="mt-5 flex gap-2">
          <Button variant="outline" className="flex-1" onClick={reject} disabled={busy}>
            <ShieldX className="h-4 w-4" />
            Decline
          </Button>
          <Button className="flex-1" onClick={accept} disabled={busy}>
            {busy ? <Spinner /> : <ShieldCheck className="h-4 w-4" />}
            Accept
          </Button>
        </div>
      </div>
    </div>
  );
}

import { useState, type FormEvent } from "react";
import { useNavigate } from "react-router-dom";
import { ArrowRight, BookUser, Star, Trash2 } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Spinner } from "@/components/ui/spinner";
import { apiRequest } from "@/lib/api";
import { useAddressBook } from "@/stores/addressBook";
import { useDeviceStore } from "@/stores/device";
import { useSessionStore } from "@/stores/session";
import type { RemoteSession } from "@/types";

export function AddressBookPage() {
  const navigate = useNavigate();
  const items = useAddressBook((s) => s.items);
  const add = useAddressBook((s) => s.add);
  const remove = useAddressBook((s) => s.remove);
  const isOnline = useDeviceStore((s) => s.isOnline);
  const deviceToken = useDeviceStore((s) => s.deviceToken);
  const setActive = useSessionStore((s) => s.setActive);
  const setStatus = useSessionStore((s) => s.setStatus);

  const [uid, setUid] = useState("");
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [connecting, setConnecting] = useState<string | null>(null);

  function submit(event: FormEvent) {
    event.preventDefault();
    setError(null);
    if (!/^\d{9}$/.test(uid)) {
      setError("Device ID must be exactly 9 digits.");
      return;
    }
    if (!name.trim()) {
      setError("Give this device a friendly name.");
      return;
    }
    add(uid, name.trim());
    setUid("");
    setName("");
  }

  async function connect(targetUid: string) {
    setConnecting(targetUid);
    try {
      const session = await apiRequest<RemoteSession>("/api/v1/sessions/request", {
        method: "POST",
        body: { target_device_uid: targetUid },
        deviceToken: deviceToken ?? undefined,
      });
      if (session.status === "accepted") {
        setActive(session);
        navigate("/session");
      } else {
        setStatus(`Connection request sent to ${targetUid}. Waiting for the host to accept.`);
        navigate("/");
      }
    } catch (err) {
      setStatus(err instanceof Error ? err.message : "Could not send the request.");
    } finally {
      setConnecting(null);
    }
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-xl font-semibold tracking-tight">Address book</h1>
        <p className="text-sm text-muted-foreground">
          Save the devices you connect to often. Saved devices are stored locally on this
          computer.
        </p>
      </div>

      <div className="grid gap-4 lg:grid-cols-3">
        <Card className="lg:col-span-2">
          <CardHeader>
            <CardTitle>Saved devices</CardTitle>
            <CardDescription>{items.length} saved</CardDescription>
          </CardHeader>
          <CardContent className="space-y-2 pt-4">
            {items.length === 0 && (
              <div className="rounded-lg border border-dashed border-border p-8 text-center text-xs text-muted-foreground">
                <BookUser className="mx-auto mb-2 h-6 w-6" />
                No saved devices yet.
              </div>
            )}
            {items.map((item) => (
              <div
                key={item.uid}
                className="flex items-center justify-between rounded-xl border border-border bg-background/40 p-3"
              >
                <div className="flex min-w-0 items-center gap-3">
                  <Star className="h-4 w-4 shrink-0 text-warning" />
                  <div className="min-w-0">
                    <div className="truncate text-sm font-medium">{item.name}</div>
                    <div className="font-mono text-[11px] tracking-wider text-muted-foreground">
                      {item.uid}
                    </div>
                  </div>
                </div>
                <div className="flex items-center gap-2">
                  <Badge tone={isOnline(item.uid) ? "success" : "neutral"} dot>
                    {isOnline(item.uid) ? "Online" : "Offline"}
                  </Badge>
                  <Button size="sm" onClick={() => connect(item.uid)} disabled={connecting === item.uid}>
                    {connecting === item.uid ? <Spinner /> : <ArrowRight className="h-3.5 w-3.5" />}
                    Connect
                  </Button>
                  <Button
                    variant="ghost"
                    size="icon"
                    onClick={() => remove(item.uid)}
                    title="Remove from address book"
                  >
                    <Trash2 className="h-4 w-4 text-danger" />
                  </Button>
                </div>
              </div>
            ))}
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardTitle>Add a device</CardTitle>
            <CardDescription>You will need the remote 9-digit ID</CardDescription>
          </CardHeader>
          <CardContent className="pt-4">
            <form onSubmit={submit} className="space-y-3">
              <div className="space-y-1.5">
                <Label htmlFor="saved-name">Friendly name</Label>
                <Input
                  id="saved-name"
                  value={name}
                  onChange={(event) => setName(event.target.value)}
                  placeholder="Office workstation"
                />
              </div>
              <div className="space-y-1.5">
                <Label htmlFor="saved-uid">Device ID</Label>
                <Input
                  id="saved-uid"
                  inputMode="numeric"
                  maxLength={9}
                  value={uid}
                  onChange={(event) => setUid(event.target.value.replace(/\D/g, ""))}
                  placeholder="123456789"
                  className="font-mono tracking-widest"
                />
              </div>
              {error && <p className="text-xs text-danger">{error}</p>}
              <Button type="submit" className="w-full">
                Save device
              </Button>
            </form>
          </CardContent>
        </Card>
      </div>
    </div>
  );
}

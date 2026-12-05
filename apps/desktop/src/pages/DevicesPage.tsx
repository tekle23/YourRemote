import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Laptop, Pencil, RefreshCw, ShieldOff, Trash2 } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { apiRequest } from "@/lib/api";
import { formatRelative } from "@/lib/utils";
import { useDeviceStore } from "@/stores/device";
import type { Device } from "@/types";

export function DevicesPage() {
  const queryClient = useQueryClient();
  const current = useDeviceStore((s) => s.device);
  const [editing, setEditing] = useState<string | null>(null);
  const [editName, setEditName] = useState("");

  const query = useQuery({
    queryKey: ["devices"],
    queryFn: () => apiRequest<Device[]>("/api/v1/devices"),
  });

  const updateMutation = useMutation({
    mutationFn: ({ id, body }: { id: string; body: Record<string, unknown> }) =>
      apiRequest<Device>(`/api/v1/devices/${id}`, { method: "PATCH", body }),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["devices"] });
      void useDeviceStore.getState().refresh();
    },
  });

  const revokeMutation = useMutation({
    mutationFn: (id: string) => apiRequest(`/api/v1/devices/${id}`, { method: "DELETE" }),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["devices"] });
      void useDeviceStore.getState().load();
    },
  });

  function startEdit(device: Device) {
    setEditing(device.id);
    setEditName(device.name);
  }

  function saveEdit(device: Device) {
    const name = editName.trim();
    if (!name) return;
    updateMutation.mutate({ id: device.id, body: { name } });
    setEditing(null);
  }

  return (
    <div className="space-y-6">
      <div className="flex items-end justify-between gap-3">
        <div>
          <h1 className="text-xl font-semibold tracking-tight">Devices</h1>
          <p className="text-sm text-muted-foreground">
            Every installation has its own identity. Revoke a device to invalidate its token
            immediately.
          </p>
        </div>
        <Button variant="outline" onClick={() => query.refetch()}>
          <RefreshCw className="h-4 w-4" />
          Refresh
        </Button>
      </div>

      <Card>
        <CardHeader>
          <CardTitle>Registered devices</CardTitle>
          <CardDescription>{query.data?.length ?? 0} device(s) in your account</CardDescription>
        </CardHeader>
        <CardContent className="pt-4">
          {query.isLoading && <p className="text-xs text-muted-foreground">Loading devices…</p>}
          {!query.isLoading && (query.data?.length ?? 0) === 0 && (
            <p className="rounded-lg border border-dashed border-border p-6 text-center text-xs text-muted-foreground">
              No devices registered yet.
            </p>
          )}
          <div className="space-y-2">
            {query.data?.map((device) => {
              const isCurrent = device.id === current?.id;
              return (
                <div
                  key={device.id}
                  className="flex flex-col gap-3 rounded-xl border border-border bg-background/40 p-3 sm:flex-row sm:items-center sm:justify-between"
                >
                  <div className="flex min-w-0 items-center gap-3">
                    <div className="flex h-10 w-10 items-center justify-center rounded-lg bg-accent text-accent-foreground">
                      <Laptop className="h-5 w-5" />
                    </div>
                    <div className="min-w-0">
                      {editing === device.id ? (
                        <div className="flex items-center gap-2">
                          <Input
                            value={editName}
                            onChange={(event) => setEditName(event.target.value)}
                            className="h-8 w-48"
                          />
                          <Button size="sm" onClick={() => saveEdit(device)}>
                            Save
                          </Button>
                          <Button size="sm" variant="ghost" onClick={() => setEditing(null)}>
                            Cancel
                          </Button>
                        </div>
                      ) : (
                        <div className="flex items-center gap-2 truncate text-sm font-medium">
                          {device.name}
                          {isCurrent && <Badge tone="primary">This device</Badge>}
                        </div>
                      )}
                      <div className="mt-0.5 flex flex-wrap items-center gap-2 text-[11px] text-muted-foreground">
                        <span className="font-mono tracking-wider">{device.device_uid}</span>
                        <span>·</span>
                        <span>{device.platform}</span>
                        <span>·</span>
                        <span>last seen {formatRelative(device.last_seen_at)}</span>
                      </div>
                    </div>
                  </div>

                  <div className="flex flex-wrap items-center gap-3">
                    <Badge tone={device.online ? "success" : "neutral"} dot>
                      {device.online ? "Online" : "Offline"}
                    </Badge>
                    <div className="flex items-center gap-2 text-xs text-muted-foreground">
                      <ShieldOff className="h-3.5 w-3.5" />
                      Unattended
                      <Switch
                        checked={device.unattended_enabled}
                        onCheckedChange={(checked) =>
                          updateMutation.mutate({
                            id: device.id,
                            body: { unattended_enabled: checked },
                          })
                        }
                        disabled={updateMutation.isPending}
                        label="Toggle unattended access"
                      />
                    </div>
                    <Button
                      variant="ghost"
                      size="icon"
                      onClick={() => startEdit(device)}
                      title="Rename device"
                    >
                      <Pencil className="h-4 w-4" />
                    </Button>
                    <Button
                      variant="ghost"
                      size="icon"
                      title="Revoke device"
                      onClick={() => {
                        if (
                          window.confirm(
                            `Revoke ${device.name}? Its device token will stop working immediately.`,
                          )
                        ) {
                          revokeMutation.mutate(device.id);
                        }
                      }}
                    >
                      <Trash2 className="h-4 w-4 text-danger" />
                    </Button>
                  </div>
                </div>
              );
            })}
          </div>
        </CardContent>
      </Card>
    </div>
  );
}

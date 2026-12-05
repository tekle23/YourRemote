import { useQuery } from "@tanstack/react-query";
import { Link } from "react-router-dom";
import { History } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { apiRequest } from "@/lib/api";
import { formatDate } from "@/lib/utils";
import type { SessionHistory } from "@/types";

const tone: Record<string, "success" | "warning" | "danger" | "neutral" | "primary"> = {
  pending: "warning",
  accepted: "primary",
  active: "success",
  rejected: "danger",
  terminated: "neutral",
  expired: "neutral",
};

export function HistoryPage() {
  const query = useQuery({
    queryKey: ["sessions", "history"],
    queryFn: () => apiRequest<SessionHistory>("/api/v1/sessions/history?limit=50"),
  });

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-xl font-semibold tracking-tight">Session history</h1>
        <p className="text-sm text-muted-foreground">
          Every session transition is recorded for auditing. Duration and participants are
          retained server-side.
        </p>
      </div>

      <Card>
        <CardHeader>
          <CardTitle>Recent sessions</CardTitle>
          <CardDescription>{query.data?.total ?? 0} total sessions</CardDescription>
        </CardHeader>
        <CardContent className="space-y-2 pt-4">
          {query.isLoading && <p className="text-xs text-muted-foreground">Loading history…</p>}
          {!query.isLoading && (query.data?.items.length ?? 0) === 0 && (
            <div className="rounded-lg border border-dashed border-border p-8 text-center text-xs text-muted-foreground">
              <History className="mx-auto mb-2 h-6 w-6" />
              No sessions yet.
            </div>
          )}
          {query.data?.items.map((session) => (
            <div
              key={session.id}
              className="flex flex-col gap-2 rounded-xl border border-border bg-background/40 p-3 sm:flex-row sm:items-center sm:justify-between"
            >
              <div className="min-w-0">
                <div className="flex items-center gap-2 text-sm font-medium">
                  <Link to={`/session/${session.id}`} className="hover:underline">
                    {session.target_name || session.host_device_uid || "Remote device"}
                  </Link>
                  <Badge tone={tone[session.status] ?? "neutral"}>{session.status}</Badge>
                </div>
                <div className="mt-0.5 text-[11px] text-muted-foreground">
                  {session.requester_name || "You"} · {session.code} ·{" "}
                  {formatDate(session.requested_at)}
                  {session.ended_reason ? ` · ${session.ended_reason}` : ""}
                </div>
              </div>
              <div className="font-mono text-[11px] text-muted-foreground">
                {session.host_device_uid} → {session.controller_device_uid}
              </div>
            </div>
          ))}
        </CardContent>
      </Card>
    </div>
  );
}

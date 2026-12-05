import { useCallback, useEffect, useState, type FormEvent, type ReactNode } from "react";
import {
  Activity,
  Building2,
  LogOut,
  MonitorSmartphone,
  RefreshCw,
  ShieldCheck,
  Users,
  Wifi,
  WifiOff,
} from "lucide-react";
import { api, ApiError, getToken, setToken } from "./api";

interface User {
  id: string;
  email: string;
  full_name: string;
  is_active: boolean;
  is_superuser: boolean;
  created_at: string;
}

interface Overview {
  users: number;
  devices: number;
  online_devices: number;
  active_sessions: number;
  pending_sessions: number;
  sessions_last_24h: number;
}

interface AdminDevice {
  id: string;
  device_uid: string;
  name: string;
  platform: string;
  owner_id: string;
  is_revoked: boolean;
  unattended_enabled: boolean;
  last_seen_at: string | null;
  online: boolean;
}

interface AdminSession {
  id: string;
  code: string;
  status: string;
  host_device_id: string;
  controller_device_id: string;
  requested_at: string;
  ended_at: string | null;
}

type View = "overview" | "users" | "devices" | "sessions";

function fmt(value: string | null) {
  if (!value) return "—";
  return new Date(value).toLocaleString();
}

export default function App() {
  const [user, setUser] = useState<User | null>(null);
  const [checking, setChecking] = useState(Boolean(getToken()));
  const [view, setView] = useState<View>("overview");
  const [error, setError] = useState<string | null>(null);

  const [overview, setOverview] = useState<Overview | null>(null);
  const [users, setUsers] = useState<User[]>([]);
  const [devices, setDevices] = useState<AdminDevice[]>([]);
  const [sessions, setSessions] = useState<AdminSession[]>([]);

  const loadView = useCallback(async (target: View) => {
    try {
      setError(null);
      if (target === "overview") setOverview(await api<Overview>("/api/v1/admin/overview"));
      if (target === "users") setUsers(await api<User[]>("/api/v1/admin/users"));
      if (target === "devices") setDevices(await api<AdminDevice[]>("/api/v1/admin/devices"));
      if (target === "sessions") setSessions(await api<AdminSession[]>("/api/v1/admin/sessions"));
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to load data");
      if (err instanceof ApiError && err.status === 401) {
        setToken(null);
        setUser(null);
      }
    }
  }, []);

  useEffect(() => {
    if (!getToken()) return;
    api<User>("/api/v1/users/me")
      .then((me) => {
        if (!me.is_superuser) {
          setError("This account is not an administrator.");
          setToken(null);
        } else {
          setUser(me);
        }
      })
      .catch(() => setToken(null))
      .finally(() => setChecking(false));
  }, []);

  useEffect(() => {
    if (user) void loadView(view);
  }, [user, view, loadView]);

  if (checking) {
    return (
      <div className="flex min-h-screen items-center justify-center text-sm text-muted-foreground">
        Loading administration…
      </div>
    );
  }

  if (!user) {
    return (
      <LoginScreen
        error={error}
        onLogin={(me) => {
          setUser(me);
          setError(null);
        }}
      />
    );
  }

  async function toggleUser(target: User, patch: Partial<Pick<User, "is_active" | "is_superuser">>) {
    try {
      const updated = await api<User>(`/api/v1/admin/users/${target.id}`, {
        method: "PATCH",
        body: patch,
      });
      setUsers((items) => items.map((item) => (item.id === updated.id ? updated : item)));
    } catch (err) {
      setError(err instanceof Error ? err.message : "Update failed");
    }
  }

  const nav: { id: View; label: string; icon: typeof Activity }[] = [
    { id: "overview", label: "Overview", icon: Activity },
    { id: "users", label: "Users", icon: Users },
    { id: "devices", label: "Devices", icon: MonitorSmartphone },
    { id: "sessions", label: "Sessions", icon: Building2 },
  ];

  return (
    <div className="flex min-h-screen">
      <aside className="flex w-60 flex-col border-r border-border bg-card p-4">
        <div className="flex items-center gap-2 px-2 py-2">
          <div className="flex h-9 w-9 items-center justify-center rounded-lg bg-primary text-white">
            <ShieldCheck className="h-5 w-5" />
          </div>
          <div>
            <div className="text-sm font-semibold">YourRemote</div>
            <div className="text-[10px] uppercase tracking-widest text-muted-foreground">
              Administration
            </div>
          </div>
        </div>
        <nav className="mt-6 space-y-1">
          {nav.map(({ id, label, icon: Icon }) => (
            <button
              key={id}
              onClick={() => setView(id)}
              className={`flex w-full items-center gap-3 rounded-lg px-3 py-2 text-sm transition-colors ${
                view === id
                  ? "bg-primary/15 text-primary"
                  : "text-muted-foreground hover:bg-muted hover:text-foreground"
              }`}
            >
              <Icon className="h-4 w-4" />
              {label}
            </button>
          ))}
        </nav>
        <div className="mt-auto rounded-lg border border-border p-3 text-xs">
          <div className="font-medium">{user.full_name || "Administrator"}</div>
          <div className="truncate text-muted-foreground">{user.email}</div>
          <button
            className="mt-3 flex items-center gap-2 text-muted-foreground hover:text-danger"
            onClick={() => {
              setToken(null);
              setUser(null);
            }}
          >
            <LogOut className="h-3.5 w-3.5" /> Sign out
          </button>
        </div>
      </aside>

      <main className="flex-1 p-6">
        <div className="mb-6 flex items-center justify-between">
          <div>
            <h1 className="text-xl font-semibold capitalize">{view}</h1>
            <p className="text-sm text-muted-foreground">
              Live operational view of users, devices, and sessions.
            </p>
          </div>
          <button
            className="flex items-center gap-2 rounded-lg border border-border px-3 py-2 text-xs hover:bg-muted"
            onClick={() => void loadView(view)}
          >
            <RefreshCw className="h-3.5 w-3.5" /> Refresh
          </button>
        </div>

        {error && (
          <div className="mb-4 rounded-lg border border-danger/40 bg-danger/10 p-3 text-xs text-danger">
            {error}
          </div>
        )}

        {view === "overview" && overview && (
          <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
            <Stat label="Users" value={overview.users} />
            <Stat label="Devices" value={overview.devices} />
            <Stat label="Devices online" value={overview.online_devices} />
            <Stat label="Active sessions" value={overview.active_sessions} />
            <Stat label="Pending requests" value={overview.pending_sessions} />
            <Stat label="Sessions (24h)" value={overview.sessions_last_24h} />
          </div>
        )}

        {view === "users" && (
          <Table
            headers={["User", "Email", "Role", "Status", "Created", "Actions"]}
            rows={users.map((item) => [
              item.full_name || "—",
              item.email,
              item.is_superuser ? "Administrator" : "Member",
              item.is_active ? "Active" : "Disabled",
              fmt(item.created_at),
              <div key={item.id} className="flex gap-2">
                <SmallButton onClick={() => void toggleUser(item, { is_active: !item.is_active })}>
                  {item.is_active ? "Disable" : "Enable"}
                </SmallButton>
                <SmallButton
                  onClick={() => void toggleUser(item, { is_superuser: !item.is_superuser })}
                >
                  {item.is_superuser ? "Demote" : "Promote"}
                </SmallButton>
              </div>,
            ])}
          />
        )}

        {view === "devices" && (
          <Table
            headers={["Device", "ID", "Platform", "Status", "Unattended", "Last seen"]}
            rows={devices.map((item) => [
              item.name,
              <span key={item.id} className="font-mono">
                {item.device_uid}
              </span>,
              item.platform,
              <span
                key={`${item.id}-s`}
                className={`inline-flex items-center gap-1 ${item.online ? "text-success" : "text-muted-foreground"}`}
              >
                {item.online ? <Wifi className="h-3 w-3" /> : <WifiOff className="h-3 w-3" />}
                {item.is_revoked ? "Revoked" : item.online ? "Online" : "Offline"}
              </span>,
              item.unattended_enabled ? "Enabled" : "Off",
              fmt(item.last_seen_at),
            ])}
          />
        )}

        {view === "sessions" && (
          <Table
            headers={["Code", "Status", "Host", "Controller", "Requested", "Ended"]}
            rows={sessions.map((item) => [
              <span key={item.id} className="font-mono">
                {item.code}
              </span>,
              item.status,
              <span key={`${item.id}-h`} className="font-mono text-[11px]">
                {item.host_device_id}
              </span>,
              <span key={`${item.id}-c`} className="font-mono text-[11px]">
                {item.controller_device_id}
              </span>,
              fmt(item.requested_at),
              fmt(item.ended_at),
            ])}
          />
        )}
      </main>
    </div>
  );
}

function Stat({ label, value }: { label: string; value: number }) {
  return (
    <div className="rounded-xl border border-border bg-card p-5">
      <div className="text-xs text-muted-foreground">{label}</div>
      <div className="mt-2 text-3xl font-semibold">{value}</div>
    </div>
  );
}

function Table({ headers, rows }: { headers: string[]; rows: ReactNode[][] }) {
  return (
    <div className="overflow-x-auto rounded-xl border border-border bg-card">
      <table className="w-full text-left text-xs">
        <thead className="border-b border-border text-muted-foreground">
          <tr>
            {headers.map((header) => (
              <th key={header} className="px-4 py-3 font-medium">
                {header}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.length === 0 && (
            <tr>
              <td colSpan={headers.length} className="px-4 py-8 text-center text-muted-foreground">
                No records.
              </td>
            </tr>
          )}
          {rows.map((row, index) => (
            <tr key={index} className="border-b border-border/60 last:border-0">
              {row.map((cell, cellIndex) => (
                <td key={cellIndex} className="px-4 py-3">
                  {cell}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function SmallButton({ children, onClick }: { children: ReactNode; onClick: () => void }) {
  return (
    <button
      onClick={onClick}
      className="rounded-md border border-border px-2 py-1 text-[11px] hover:bg-muted"
    >
      {children}
    </button>
  );
}

function LoginScreen({ error, onLogin }: { error: string | null; onLogin: (user: User) => void }) {
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [localError, setLocalError] = useState<string | null>(null);

  async function submit(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    setLocalError(null);
    try {
      const data = await api<{ user: User; tokens: { access_token: string } }>(
        "/api/v1/auth/login",
        { method: "POST", body: { email, password } },
      );
      if (!data.user.is_superuser) {
        setLocalError("This account is not an administrator.");
        return;
      }
      setToken(data.tokens.access_token);
      onLogin(data.user);
    } catch (err) {
      setLocalError(err instanceof Error ? err.message : "Sign in failed");
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="flex min-h-screen items-center justify-center p-6">
      <form
        onSubmit={submit}
        className="w-full max-w-sm rounded-2xl border border-border bg-card p-6"
      >
        <div className="mb-6 flex items-center gap-3">
          <div className="flex h-10 w-10 items-center justify-center rounded-xl bg-primary text-white">
            <ShieldCheck className="h-5 w-5" />
          </div>
          <div>
            <div className="text-sm font-semibold">YourRemote</div>
            <div className="text-[10px] uppercase tracking-widest text-muted-foreground">
              Administration
            </div>
          </div>
        </div>
        {(localError || error) && (
          <div className="mb-4 rounded-lg border border-danger/40 bg-danger/10 p-2 text-xs text-danger">
            {localError || error}
          </div>
        )}
        <label className="text-xs text-muted-foreground">Email</label>
        <input
          type="email"
          required
          value={email}
          onChange={(event) => setEmail(event.target.value)}
          className="mt-1 mb-3 w-full rounded-lg border border-border bg-background px-3 py-2 text-sm"
        />
        <label className="text-xs text-muted-foreground">Password</label>
        <input
          type="password"
          required
          value={password}
          onChange={(event) => setPassword(event.target.value)}
          className="mt-1 mb-4 w-full rounded-lg border border-border bg-background px-3 py-2 text-sm"
        />
        <button
          type="submit"
          disabled={busy}
          className="w-full rounded-lg bg-primary px-3 py-2 text-sm font-medium text-white disabled:opacity-60"
        >
          {busy ? "Signing in…" : "Sign in"}
        </button>
      </form>
    </div>
  );
}

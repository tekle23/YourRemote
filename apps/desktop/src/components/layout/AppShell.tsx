import { useEffect } from "react";
import { NavLink, Outlet, useNavigate } from "react-router-dom";
import {
  BookUser,
  History,
  LayoutDashboard,
  LogOut,
  MonitorSmartphone,
  Settings,
  Wifi,
  WifiOff,
} from "lucide-react";
import { Logo } from "@/components/layout/Logo";
import { ThemeToggle } from "@/components/layout/ThemeToggle";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { IncomingRequestDialog } from "@/components/session/IncomingRequestDialog";
import { signaling } from "@/lib/signaling";
import { cn } from "@/lib/utils";
import { useAuthStore } from "@/stores/auth";
import { useDeviceStore } from "@/stores/device";

const navigation = [
  { to: "/", label: "Dashboard", icon: LayoutDashboard, end: true },
  { to: "/devices", label: "Devices", icon: MonitorSmartphone },
  { to: "/address-book", label: "Address book", icon: BookUser },
  { to: "/history", label: "History", icon: History },
  { to: "/settings", label: "Settings", icon: Settings },
];

export function AppShell() {
  const navigate = useNavigate();
  const user = useAuthStore((s) => s.user);
  const logout = useAuthStore((s) => s.logout);
  const device = useDeviceStore((s) => s.device);
  const deviceToken = useDeviceStore((s) => s.deviceToken);
  const connection = useDeviceStore((s) => s.connection);
  const load = useDeviceStore((s) => s.load);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    if (device && deviceToken) {
      signaling.connect(device.device_uid, deviceToken);
    }
    return () => signaling.disconnect();
  }, [device?.device_uid, deviceToken]);

  const initials = (user?.full_name || user?.email || "?")
    .split(/[\s@]+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((part) => part[0]?.toUpperCase())
    .join("");

  async function handleLogout() {
    signaling.disconnect();
    await logout();
    navigate("/login", { replace: true });
  }

  return (
    <div className="flex h-full min-h-screen bg-background text-foreground">
      <aside className="hidden w-64 flex-col border-r border-border bg-card/60 p-4 md:flex">
        <div className="px-1 py-2">
          <Logo />
        </div>
        <nav className="mt-6 flex flex-1 flex-col gap-1">
          {navigation.map(({ to, label, icon: Icon, end }) => (
            <NavLink
              key={to}
              to={to}
              end={end}
              className={({ isActive }) =>
                cn(
                  "flex items-center gap-3 rounded-lg px-3 py-2 text-sm font-medium transition-colors",
                  isActive
                    ? "bg-accent text-accent-foreground"
                    : "text-muted-foreground hover:bg-muted hover:text-foreground",
                )
              }
            >
              <Icon className="h-4 w-4" />
              {label}
            </NavLink>
          ))}
        </nav>
        <div className="rounded-xl border border-border bg-background/60 p-3">
          <div className="text-[11px] uppercase tracking-wide text-muted-foreground">
            This device
          </div>
          <div className="mt-1 font-mono text-lg font-semibold tracking-wider">
            {device?.device_uid ?? "·········"}
          </div>
          <div className="mt-1 flex items-center gap-1.5 text-xs text-muted-foreground">
            {connection === "online" ? (
              <Wifi className="h-3.5 w-3.5 text-success" />
            ) : (
              <WifiOff className="h-3.5 w-3.5" />
            )}
            {connection === "online"
              ? "Connected for incoming sessions"
              : connection === "connecting"
                ? "Connecting…"
                : "Offline"}
          </div>
        </div>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        <header className="flex h-16 items-center justify-between gap-3 border-b border-border bg-card/60 px-4 md:px-6">
          <div className="flex items-center gap-3 md:hidden">
            <Logo compact />
          </div>
          <div className="hidden items-center gap-2 md:flex">
            <Badge tone={connection === "online" ? "success" : "neutral"} dot>
              {connection === "online" ? "Online" : connection === "connecting" ? "Connecting" : "Offline"}
            </Badge>
            <span className="text-xs text-muted-foreground">
              Device ID <span className="font-mono text-foreground">{device?.device_uid ?? "—"}</span>
            </span>
          </div>
          <div className="flex items-center gap-2">
            <ThemeToggle />
            <div className="hidden text-right sm:block">
              <div className="text-xs font-medium">{user?.full_name || "Account"}</div>
              <div className="text-[11px] text-muted-foreground">{user?.email}</div>
            </div>
            <div className="flex h-9 w-9 items-center justify-center rounded-full bg-accent text-xs font-semibold text-accent-foreground">
              {initials || "YR"}
            </div>
            <Button variant="ghost" size="icon" onClick={handleLogout} title="Sign out">
              <LogOut className="h-4 w-4" />
            </Button>
          </div>
        </header>

        <main className="min-w-0 flex-1 overflow-y-auto p-4 md:p-6">
          <div className="mx-auto w-full max-w-6xl animate-fade-in">
            <Outlet />
          </div>
        </main>
      </div>

      <IncomingRequestDialog />
    </div>
  );
}

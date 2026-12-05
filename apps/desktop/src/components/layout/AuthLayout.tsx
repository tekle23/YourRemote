import type { ReactNode } from "react";
import { CheckCircle2, Lock, MonitorSmartphone, ShieldCheck } from "lucide-react";
import { Logo } from "@/components/layout/Logo";
import { ThemeToggle } from "@/components/layout/ThemeToggle";

const features = [
  { icon: ShieldCheck, text: "Explicit consent for every interactive session" },
  { icon: Lock, text: "Device-scoped tokens, Argon2id passwords, hashed refresh tokens" },
  { icon: MonitorSmartphone, text: "One dashboard for all of your Windows devices" },
];

export function AuthLayout({
  title,
  subtitle,
  children,
  footer,
}: {
  title: string;
  subtitle: string;
  children: ReactNode;
  footer?: ReactNode;
}) {
  return (
    <div className="grid min-h-screen bg-background text-foreground lg:grid-cols-2">
      <div className="yr-grid-bg relative hidden flex-col justify-between border-r border-border p-10 lg:flex">
        <Logo />
        <div className="max-w-md">
          <h1 className="text-3xl font-semibold leading-tight tracking-tight">
            Secure remote access,
            <br />
            without the guesswork.
          </h1>
          <p className="mt-4 text-sm text-muted-foreground">
            YourRemote keeps sessions visible, authorized, and auditable. Connect to your own
            devices or help the people who trust you.
          </p>
          <ul className="mt-8 space-y-3">
            {features.map(({ icon: Icon, text }) => (
              <li key={text} className="flex items-start gap-3 text-sm">
                <Icon className="mt-0.5 h-4 w-4 text-primary" />
                <span className="text-muted-foreground">{text}</span>
              </li>
            ))}
          </ul>
        </div>
        <div className="flex items-center gap-2 text-xs text-muted-foreground">
          <CheckCircle2 className="h-3.5 w-3.5 text-success" />
          Phase 1 foundation · Windows desktop
        </div>
      </div>

      <div className="flex flex-col">
        <div className="flex items-center justify-between p-5 lg:justify-end">
          <div className="lg:hidden">
            <Logo />
          </div>
          <ThemeToggle />
        </div>
        <div className="flex flex-1 items-center justify-center p-6">
          <div className="w-full max-w-sm animate-fade-in">
            <div className="mb-6">
              <h2 className="text-2xl font-semibold tracking-tight">{title}</h2>
              <p className="mt-1 text-sm text-muted-foreground">{subtitle}</p>
            </div>
            {children}
            {footer && <div className="mt-6 text-center text-sm">{footer}</div>}
          </div>
        </div>
      </div>
    </div>
  );
}

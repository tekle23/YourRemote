import { invoke } from "@tauri-apps/api/core";
import type {
  CaptureProbe,
  DeviceIdentity,
  EncoderProbe,
  IceServer,
  MonitorInfo,
  RemoteInputEvent,
  SystemInfo,
} from "@/types";

const PREFERRED_MONITOR_KEY = "yr.preferredMonitorId";

export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function getPreferredMonitorId(): number | undefined {
  const value = localStorage.getItem(PREFERRED_MONITOR_KEY);
  if (value === null) return undefined;
  const parsed = Number(value);
  return Number.isSafeInteger(parsed) && parsed >= 0 ? parsed : undefined;
}

export function setPreferredMonitorId(monitorId: number | undefined): void {
  if (monitorId === undefined) localStorage.removeItem(PREFERRED_MONITOR_KEY);
  else localStorage.setItem(PREFERRED_MONITOR_KEY, String(monitorId));
}

export async function getDeviceIdentity(): Promise<DeviceIdentity | null> {
  if (!isTauri()) {
    const raw = localStorage.getItem("yr.devIdentity");
    if (raw) return JSON.parse(raw) as DeviceIdentity;
    return {
      publicKey: "web-preview",
      fingerprint: "web-preview",
      keyPath: "",
      algorithm: "ed25519",
    };
  }
  try {
    return await invoke<DeviceIdentity>("get_device_identity");
  } catch {
    return null;
  }
}

export async function getSystemInfo(): Promise<SystemInfo> {
  if (!isTauri()) {
    return {
      platform: "web",
      osVersion: navigator.userAgent,
      hostname: "browser-preview",
      appVersion: "0.1.0",
      arch: "unknown",
    };
  }
  return invoke<SystemInfo>("get_system_info");
}

export async function secureSet(key: string, value: string): Promise<void> {
  if (isTauri()) {
    await invoke("secure_store_set", { key, value });
  } else {
    localStorage.setItem(`yr.secure.${key}`, value);
  }
}

export async function secureGet(key: string): Promise<string | null> {
  if (isTauri()) {
    try {
      return await invoke<string | null>("secure_store_get", { key });
    } catch {
      return null;
    }
  }
  return localStorage.getItem(`yr.secure.${key}`);
}

export async function getMonitors(): Promise<MonitorInfo[]> {
  if (!isTauri()) return [];
  return invoke<MonitorInfo[]>("engine_monitors");
}

export async function captureProbe(monitorId?: number): Promise<CaptureProbe | null> {
  if (!isTauri()) return null;
  return invoke<CaptureProbe>("capture_probe", {
    monitorId: monitorId ?? null,
  });
}

export async function encoderProbe(monitorId?: number): Promise<EncoderProbe | null> {
  if (!isTauri()) return null;
  return invoke<EncoderProbe>("encoder_probe", {
    monitorId: monitorId ?? null,
  });
}

export async function startWebRtcHost(
  sessionId: string,
  offerSdp: string,
  iceServers: IceServer[],
  monitorId: number | undefined = getPreferredMonitorId(),
  inputAllowed = false,
): Promise<string> {
  if (!isTauri()) {
    throw new Error("WebRTC hosting requires the desktop app.");
  }
  return invoke<string>("webrtc_start_host", {
    sessionId,
    offerSdp,
    iceServers: iceServers.map((server) => ({
      urls: Array.isArray(server.urls) ? server.urls : [server.urls],
      username: server.username ?? null,
      credential: server.credential ?? null,
    })),
    monitorId: monitorId ?? null,
    inputAllowed,
  });
}

export async function addWebRtcHostCandidate(
  sessionId: string,
  candidate: RTCIceCandidateInit,
): Promise<void> {
  if (!isTauri()) return;
  await invoke("webrtc_add_host_candidate", { sessionId, candidate });
}

export async function restartWebRtcHost(sessionId: string, offerSdp: string): Promise<string> {
  if (!isTauri()) throw new Error("WebRTC hosting requires the desktop app.");
  return invoke<string>("webrtc_restart_host", { sessionId, offerSdp });
}

export async function setHostInputEnabled(sessionId: string, enabled: boolean): Promise<void> {
  if (!isTauri()) throw new Error("Host input control requires the desktop app.");
  await invoke("webrtc_set_host_input", { sessionId, enabled });
}

export async function setHostMonitor(sessionId: string, monitorId: number): Promise<void> {
  if (!isTauri()) throw new Error("Display switching requires the desktop app.");
  await invoke("webrtc_set_host_monitor", { sessionId, monitorId });
}

export async function injectRemoteInput(
  sessionId: string,
  event: RemoteInputEvent,
): Promise<void> {
  if (!isTauri()) return;
  await invoke("inject_remote_input", { sessionId, event });
}

export async function closeWebRtcHost(sessionId: string): Promise<void> {
  if (!isTauri()) return;
  try {
    await invoke("webrtc_close_host", { sessionId });
  } catch {
    /* the host session may already have been closed */
  }
}

export async function secureDelete(key: string): Promise<void> {
  if (isTauri()) {
    try {
      await invoke("secure_store_delete", { key });
    } catch {
      /* ignore */
    }
  } else {
    localStorage.removeItem(`yr.secure.${key}`);
  }
}

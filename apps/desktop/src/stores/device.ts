import { create } from "zustand";
import { apiRequest } from "@/lib/api";
import { getDeviceIdentity, getSystemInfo, secureDelete, secureGet, secureSet } from "@/lib/tauri";
import type {
  Device,
  DeviceIdentity,
  DeviceRegisterResponse,
  IceServer,
  SystemInfo,
} from "@/types";

const DEVICE_META_KEY = "yr.device";
const DEVICE_TOKEN_KEY = "device_token";

interface DeviceMeta {
  id: string;
  device_uid: string;
}

interface DeviceState {
  device: Device | null;
  deviceToken: string | null;
  identity: DeviceIdentity | null;
  systemInfo: SystemInfo | null;
  iceServers: IceServer[];
  presence: Record<string, boolean>;
  connection: "offline" | "connecting" | "online";
  loading: boolean;
  error: string | null;
  load: () => Promise<void>;
  refresh: () => Promise<void>;
  refreshIceServers: () => Promise<IceServer[]>;
  rename: (name: string) => Promise<void>;
  setUnattended: (enabled: boolean) => Promise<void>;
  revoke: () => Promise<void>;
  setPresenceList: (uids: string[]) => void;
  setPresence: (uid: string, online: boolean) => void;
  setIceServers: (servers: IceServer[]) => void;
  setConnection: (state: "offline" | "connecting" | "online") => void;
  isOnline: (uid: string) => boolean;
}

function readMeta(): DeviceMeta | null {
  const raw = localStorage.getItem(DEVICE_META_KEY);
  if (!raw) return null;
  try {
    return JSON.parse(raw) as DeviceMeta;
  } catch {
    return null;
  }
}

function writeMeta(meta: DeviceMeta) {
  localStorage.setItem(DEVICE_META_KEY, JSON.stringify(meta));
}

async function fetchOwnedDevice(id: string): Promise<Device | null> {
  try {
    return await apiRequest<Device>(`/api/v1/devices/${id}`);
  } catch {
    return null;
  }
}

export const useDeviceStore = create<DeviceState>((set, get) => ({
  device: null,
  deviceToken: null,
  identity: null,
  systemInfo: null,
  iceServers: [],
  presence: {},
  connection: "offline",
  loading: false,
  error: null,

  async load() {
    if (get().loading) return;
    set({ loading: true, error: null });
    try {
      const [identity, systemInfo] = await Promise.all([getDeviceIdentity(), getSystemInfo()]);
      const token = await secureGet(DEVICE_TOKEN_KEY);
      const meta = readMeta();

      if (token && meta) {
        const device = await fetchOwnedDevice(meta.id);
        if (device) {
          set({ device, deviceToken: token, identity, systemInfo, loading: false });
          return;
        }
      }

      const data = await apiRequest<DeviceRegisterResponse>("/api/v1/devices/register", {
        method: "POST",
        body: {
          name: systemInfo.hostname || "Windows workstation",
          platform: systemInfo.platform || "windows",
          os_version: systemInfo.osVersion,
          app_version: systemInfo.appVersion,
          public_key: identity?.publicKey ?? null,
          fingerprint: identity?.fingerprint ?? null,
        },
      });
      await secureSet(DEVICE_TOKEN_KEY, data.device_token);
      writeMeta({ id: data.device.id, device_uid: data.device.device_uid });
      set({
        device: data.device,
        deviceToken: data.device_token,
        identity,
        systemInfo,
        loading: false,
      });
    } catch (error) {
      set({
        loading: false,
        error: error instanceof Error ? error.message : "Failed to prepare this device",
      });
    }
  },

  async refresh() {
    const device = get().device;
    if (!device) return;
    const fresh = await fetchOwnedDevice(device.id);
    if (fresh) set({ device: fresh });
  },

  async refreshIceServers() {
    const deviceToken = get().deviceToken;
    if (!deviceToken) return [];
    try {
      const response = await apiRequest<{ ice_servers: IceServer[] }>(
        "/api/v1/devices/ice-servers",
        { auth: false, deviceToken },
      );
      set({ iceServers: response.ice_servers });
      return response.ice_servers;
    } catch {
      return get().iceServers;
    }
  },

  async rename(name) {
    const device = get().device;
    if (!device) return;
    const updated = await apiRequest<Device>(`/api/v1/devices/${device.id}`, {
      method: "PATCH",
      body: { name },
    });
    set({ device: updated });
  },

  async setUnattended(enabled) {
    const device = get().device;
    if (!device) return;
    const updated = await apiRequest<Device>(`/api/v1/devices/${device.id}`, {
      method: "PATCH",
      body: { unattended_enabled: enabled },
    });
    set({ device: updated });
  },

  async revoke() {
    const device = get().device;
    if (!device) return;
    await apiRequest(`/api/v1/devices/${device.id}`, { method: "DELETE" });
    await secureDelete(DEVICE_TOKEN_KEY);
    localStorage.removeItem(DEVICE_META_KEY);
    set({ device: null, deviceToken: null });
  },

  setPresenceList(uids) {
    const presence: Record<string, boolean> = {};
    for (const uid of uids) presence[uid] = true;
    set({ presence });
  },

  setPresence(uid, online) {
    set({ presence: { ...get().presence, [uid]: online } });
  },

  setIceServers(iceServers) {
    set({ iceServers });
  },

  setConnection(connection) {
    set({ connection });
  },

  isOnline(uid) {
    return get().presence[uid] ?? false;
  },
}));

import { apiRequest, websocketUrl } from "@/lib/api";
import { useDeviceStore } from "@/stores/device";
import { useSessionStore } from "@/stores/session";
import type { IceServer, RemoteInputEvent, RemoteSession, WebRtcSignal } from "@/types";

type ServerMessage = Record<string, unknown> & { type: string };
type WebRtcListener = (message: WebRtcSignal) => void;
type InputListener = (message: { session_id: string; event: RemoteInputEvent }) => void;

class SignalingClient {
  private socket: WebSocket | null = null;
  private heartbeat: ReturnType<typeof setInterval> | null = null;
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  private attempts = 0;
  private shouldReconnect = false;
  private deviceUid = "";
  private deviceToken = "";
  private iceRefreshTimer: ReturnType<typeof setTimeout> | null = null;
  private webrtcListeners = new Set<WebRtcListener>();
  private pendingWebrtc: WebRtcSignal[] = [];
  private inputListeners = new Set<InputListener>();

  connect(deviceUid: string, deviceToken: string) {
    this.deviceUid = deviceUid;
    this.deviceToken = deviceToken;
    this.shouldReconnect = true;
    this.open();
  }

  private open() {
    this.cleanupSocket();
    useDeviceStore.getState().setConnection("connecting");
    let socket: WebSocket;
    try {
      socket = new WebSocket(websocketUrl());
    } catch {
      this.scheduleReconnect();
      return;
    }
    this.socket = socket;

    socket.onopen = () => {
      socket.send(
        JSON.stringify({
          type: "auth",
          v: 1,
          device_uid: this.deviceUid,
          device_token: this.deviceToken,
          client: { name: "YourRemote Desktop", app_version: "0.1.0", platform: "windows" },
        }),
      );
    };

    socket.onmessage = (event) => {
      let message: ServerMessage;
      try {
        message = JSON.parse(event.data as string) as ServerMessage;
      } catch {
        return;
      }
      void this.handle(message);
    };

    socket.onclose = (event) => {
      useDeviceStore.getState().setConnection("offline");
      this.stopHeartbeat();
      if (event.code === 4401) {
        this.shouldReconnect = false;
        return;
      }
      this.scheduleReconnect();
    };

    socket.onerror = () => {
      useDeviceStore.getState().setConnection("offline");
    };
  }

  private async handle(message: ServerMessage) {
    const deviceStore = useDeviceStore.getState();
    const sessionStore = useSessionStore.getState();

    switch (message.type) {
      case "auth.ok": {
        this.attempts = 0;
        deviceStore.setConnection("online");
        const online = (message.online_device_uids as string[] | undefined) ?? [];
        const iceServers = (message.ice_servers as IceServer[] | undefined) ?? [];
        deviceStore.setPresenceList(online);
        deviceStore.setIceServers(iceServers);
        this.scheduleIceRefresh(iceServers);
        this.startHeartbeat();
        break;
      }
      case "presence": {
        const uid = message.device_uid as string;
        const status = message.status as string;
        if (uid) deviceStore.setPresence(uid, status === "online");
        break;
      }
      case "session.request": {
        const payload = message.session as {
          id: string;
          code: string;
          requester: { device_uid: string | null; name: string | null; user_name: string | null };
          permissions: { view: boolean; control: boolean; file_transfer: boolean; clipboard: boolean; audio: boolean };
          requested_at: string;
        };
        sessionStore.setIncoming({ ...payload });
        break;
      }
      case "session.accepted": {
        const id = message.session_id as string;
        sessionStore.setStatus("Session accepted");
        if (id) {
          try {
            const session = await apiRequest<RemoteSession>(`/api/v1/sessions/${id}`);
            sessionStore.setActive(session);
          } catch {
            /* keep status only */
          }
        }
        break;
      }
      case "session.rejected": {
        sessionStore.setStatus("The host declined the connection request.");
        sessionStore.setIncoming(null);
        break;
      }
      case "session.terminated": {
        const id = message.session_id as string;
        sessionStore.setStatus("The remote session ended.");
        const active = sessionStore.active;
        if (active && active.id === id) {
          sessionStore.setActive({ ...active, status: "terminated" });
        }
        sessionStore.setIncoming(null);
        break;
      }
      case "webrtc.offer":
      case "webrtc.answer":
      case "webrtc.ice": {
        this.emitWebrtc(message as WebRtcSignal);
        break;
      }
      case "input.event": {
        const sessionId = message.session_id as string;
        const event = message.event as RemoteInputEvent | undefined;
        if (sessionId && event) {
          for (const listener of this.inputListeners) listener({ session_id: sessionId, event });
        }
        break;
      }
      case "error": {
        sessionStore.setStatus(String(message.message ?? "Signaling error"));
        break;
      }
      default:
        break;
    }
  }

  subscribeWebrtc(listener: WebRtcListener): () => void {
    this.webrtcListeners.add(listener);
    if (this.pendingWebrtc.length > 0) {
      const pending = this.pendingWebrtc;
      this.pendingWebrtc = [];
      for (const message of pending) listener(message);
    }
    return () => {
      this.webrtcListeners.delete(listener);
    };
  }

  subscribeInput(listener: InputListener): () => void {
    this.inputListeners.add(listener);
    return () => this.inputListeners.delete(listener);
  }

  private emitWebrtc(message: WebRtcSignal) {
    if (this.webrtcListeners.size === 0) {
      this.pendingWebrtc.push(message);
      if (this.pendingWebrtc.length > 32) this.pendingWebrtc.shift();
      return;
    }
    for (const listener of this.webrtcListeners) listener(message);
  }

  private startHeartbeat() {
    this.stopHeartbeat();
    this.heartbeat = setInterval(() => {
      this.send({ type: "ping", v: 1 });
    }, 25_000);
  }

  private scheduleIceRefresh(servers: IceServer[]) {
    if (this.iceRefreshTimer) {
      clearTimeout(this.iceRefreshTimer);
      this.iceRefreshTimer = null;
    }
    const expiresAt = servers
      .map((server) => server.expires_at)
      .filter((value): value is number => typeof value === "number")
      .sort((a, b) => b - a)[0];
    if (!expiresAt) return;
    const refreshInMs = Math.max(30_000, (expiresAt * 1000 - Date.now()) - 5 * 60 * 1000);
    this.iceRefreshTimer = setTimeout(() => {
      this.iceRefreshTimer = null;
      void useDeviceStore
        .getState()
        .refreshIceServers()
        .then((servers) => this.scheduleIceRefresh(servers));
    }, refreshInMs);
  }

  private stopHeartbeat() {
    if (this.heartbeat) {
      clearInterval(this.heartbeat);
      this.heartbeat = null;
    }
  }

  private scheduleReconnect() {
    if (!this.shouldReconnect) return;
    if (this.reconnectTimer) return;
    const delay = Math.min(30_000, 1000 * 2 ** Math.min(this.attempts, 5));
    this.attempts += 1;
    this.reconnectTimer = setTimeout(() => {
      this.reconnectTimer = null;
      if (this.shouldReconnect) this.open();
    }, delay);
  }

  private cleanupSocket() {
    if (this.socket) {
      this.socket.onopen = null;
      this.socket.onmessage = null;
      this.socket.onclose = null;
      this.socket.onerror = null;
      if (this.socket.readyState === WebSocket.OPEN || this.socket.readyState === WebSocket.CONNECTING) {
        this.socket.close();
      }
      this.socket = null;
    }
    this.stopHeartbeat();
    this.stopIceRefresh();
  }

  private stopIceRefresh() {
    if (this.iceRefreshTimer) {
      clearTimeout(this.iceRefreshTimer);
      this.iceRefreshTimer = null;
    }
  }

  send(payload: Record<string, unknown>): boolean {
    if (this.socket && this.socket.readyState === WebSocket.OPEN) {
      this.socket.send(JSON.stringify(payload));
      return true;
    }
    return false;
  }

  disconnect() {
    this.shouldReconnect = false;
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    this.cleanupSocket();
    this.pendingWebrtc = [];
    useDeviceStore.getState().setConnection("offline");
    useDeviceStore.getState().setPresenceList([]);
  }

  isConnected(): boolean {
    return this.socket?.readyState === WebSocket.OPEN;
  }
}

export const signaling = new SignalingClient();

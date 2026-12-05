export interface User {
  id: string;
  email: string;
  full_name: string;
  is_active: boolean;
  is_superuser: boolean;
  created_at: string;
}

export interface TokenPair {
  access_token: string;
  token_type: string;
  expires_at: string;
  refresh_token: string;
  refresh_expires_at: string;
}

export interface AuthResponse {
  user: User;
  tokens: TokenPair;
}

export interface Device {
  id: string;
  device_uid: string;
  name: string;
  platform: string;
  os_version: string;
  app_version: string;
  fingerprint: string | null;
  unattended_enabled: boolean;
  is_revoked: boolean;
  last_seen_at: string | null;
  created_at: string;
  online: boolean;
}

export interface DeviceRegisterResponse {
  device: Device;
  device_token: string;
}

export interface SessionPermissions {
  view: boolean;
  control: boolean;
  file_transfer: boolean;
  clipboard: boolean;
  audio: boolean;
}

export interface RemoteSession {
  id: string;
  code: string;
  status: "pending" | "accepted" | "active" | "rejected" | "terminated" | "expired";
  permissions: Partial<SessionPermissions>;
  host_device_uid: string | null;
  controller_device_uid: string | null;
  requester_name: string | null;
  target_name: string | null;
  requested_at: string;
  accepted_at: string | null;
  started_at: string | null;
  ended_at: string | null;
  ended_reason: string | null;
  expires_at: string | null;
}

export interface SessionEvent {
  id: string;
  event_type: string;
  created_at: string;
  data: Record<string, unknown>;
}

export interface SessionHistory {
  items: RemoteSession[];
  total: number;
  limit: number;
  offset: number;
}

export interface DeviceIdentity {
  publicKey: string;
  fingerprint: string;
  keyPath: string;
  algorithm: string;
}

export interface SystemInfo {
  platform: string;
  osVersion: string;
  hostname: string;
  appVersion: string;
  arch: string;
}

export interface IncomingSessionRequest {
  id: string;
  code: string;
  requester: {
    device_uid: string | null;
    name: string | null;
    user_name: string | null;
  };
  permissions: SessionPermissions;
  requested_at: string;
}

export interface MonitorInfo {
  id: number;
  name: string;
  x: number;
  y: number;
  width: number;
  height: number;
  primary: boolean;
  scaleFactor: number;
}

export interface CaptureProbe {
  monitor: MonitorInfo;
  backend: string;
  width: number;
  height: number;
  stride: number;
  bytes: number;
  checksum: string;
  captureMs: number;
  convertMs: number;
  timestampMs: number;
  nv12Bytes: number;
  i420Bytes: number;
  lumaMean: number;
  chromaMean: number;
  nonBlackRatio: number;
  dirtyRects: number;
  moves: number;
  pointerVisible: boolean;
  cursorComposited: boolean;
}

export interface EncoderProbe {
  backend: string;
  width: number;
  height: number;
  fps: number;
  bitrateBps: number;
  inputBytes: number;
  framesSubmitted: number;
  framesEmitted: number;
  encodedBytes: number;
  keyframes: number;
  keyframeRatio: number;
  encodeMs: number;
  firstTimestampMs: number | null;
  lastTimestampMs: number | null;
  checksum: string;
}

export interface IceServer {
  urls: string | string[];
  username?: string;
  credential?: string;
  expires_at?: number;
}

export type WebRtcSignal =
  | { type: "webrtc.offer"; session_id: string; sdp: string }
  | { type: "webrtc.answer"; session_id: string; sdp: string }
  | {
      type: "webrtc.ice";
      session_id: string;
      candidate: Record<string, unknown> | null;
    };

export interface RemoteInputEvent {
  kind: "mouse.move" | "mouse.button" | "mouse.wheel" | "key" | "text";
  [key: string]: unknown;
}

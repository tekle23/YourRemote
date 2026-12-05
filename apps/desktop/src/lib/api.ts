import type { TokenPair } from "@/types";

const DEFAULT_BASE = import.meta.env.VITE_API_URL ?? "http://127.0.0.1:8000";
const STORAGE_BASE = "yr.apiBase";

let baseUrl = localStorage.getItem(STORAGE_BASE) || DEFAULT_BASE;
let accessToken: string | null = null;
let refreshToken: string | null = null;
let refreshPromise: Promise<boolean> | null = null;
let tokenListener: ((tokens: TokenPair | null) => void) | null = null;

export class ApiError extends Error {
  status: number;
  code: string;

  constructor(message: string, status: number, code = "request_failed") {
    super(message);
    this.name = "ApiError";
    this.status = status;
    this.code = code;
  }
}

export function getApiBase(): string {
  return baseUrl;
}

export function setApiBase(url: string): void {
  baseUrl = url.replace(/\/+$/, "");
  localStorage.setItem(STORAGE_BASE, baseUrl);
}

export function getAccessToken(): string | null {
  return accessToken;
}

export function getRefreshToken(): string | null {
  return refreshToken;
}

export function setTokens(tokens: TokenPair | null): void {
  accessToken = tokens?.access_token ?? null;
  refreshToken = tokens?.refresh_token ?? null;
}

export function setAccessToken(token: string | null): void {
  accessToken = token;
}

export function setRefreshToken(token: string | null): void {
  refreshToken = token;
}

export function onTokenChange(listener: ((tokens: TokenPair | null) => void) | null): void {
  tokenListener = listener;
}

export function websocketUrl(): string {
  return `${baseUrl.replace(/^http/, "ws")}/api/v1/signaling`;
}

interface RequestOptions {
  method?: string;
  body?: unknown;
  auth?: boolean;
  deviceToken?: string;
  retryOnUnauthorized?: boolean;
}

async function refreshTokens(): Promise<boolean> {
  if (!refreshToken) return false;
  if (!refreshPromise) {
    refreshPromise = (async () => {
      try {
        const response = await fetch(`${baseUrl}/api/v1/auth/refresh`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ refresh_token: refreshToken }),
        });
        if (!response.ok) {
          setTokens(null);
          tokenListener?.(null);
          return false;
        }
        const tokens = (await response.json()) as TokenPair;
        setTokens(tokens);
        tokenListener?.(tokens);
        return true;
      } catch {
        return false;
      } finally {
        refreshPromise = null;
      }
    })();
  }
  return refreshPromise;
}

export async function apiRequest<T>(path: string, options: RequestOptions = {}): Promise<T> {
  const {
    method = "GET",
    body,
    auth = true,
    deviceToken,
    retryOnUnauthorized = true,
  } = options;

  const headers: Record<string, string> = {};
  if (body !== undefined) headers["Content-Type"] = "application/json";
  if (auth && accessToken) headers.Authorization = `Bearer ${accessToken}`;
  if (deviceToken) headers["X-Device-Token"] = deviceToken;

  let response: Response;
  try {
    response = await fetch(`${baseUrl}${path}`, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch {
    throw new ApiError(
      "Cannot reach the YourRemote server. Check your connection and API address.",
      0,
      "network_error",
    );
  }

  if (response.status === 401 && auth && retryOnUnauthorized) {
    const refreshed = await refreshTokens();
    if (refreshed) {
      return apiRequest<T>(path, { ...options, retryOnUnauthorized: false });
    }
  }

  if (response.status === 204) {
    return undefined as T;
  }

  const text = await response.text();
  let payload: unknown = null;
  if (text) {
    try {
      payload = JSON.parse(text);
    } catch {
      payload = null;
    }
  }

  if (!response.ok) {
    const detail = (payload as { detail?: unknown } | null)?.detail;
    if (typeof detail === "object" && detail !== null) {
      const obj = detail as { code?: string; message?: string };
      throw new ApiError(obj.message ?? "Request failed", response.status, obj.code);
    }
    if (typeof detail === "string") {
      throw new ApiError(detail, response.status);
    }
    throw new ApiError("Request failed", response.status);
  }

  return payload as T;
}

export async function restoreSessionWithRefresh(): Promise<boolean> {
  return refreshTokens();
}

export const API_BASE = import.meta.env.VITE_API_URL ?? "http://127.0.0.1:8000";

let accessToken = sessionStorage.getItem("yr.admin.access") ?? "";

export function setToken(token: string | null) {
  accessToken = token ?? "";
  if (token) sessionStorage.setItem("yr.admin.access", token);
  else sessionStorage.removeItem("yr.admin.access");
}

export function getToken() {
  return accessToken;
}

export class ApiError extends Error {
  status: number;
  constructor(message: string, status: number) {
    super(message);
    this.status = status;
  }
}

export async function api<T>(path: string, options: { method?: string; body?: unknown } = {}) {
  const response = await fetch(`${API_BASE}${path}`, {
    method: options.method ?? "GET",
    headers: {
      ...(options.body !== undefined ? { "Content-Type": "application/json" } : {}),
      ...(accessToken ? { Authorization: `Bearer ${accessToken}` } : {}),
    },
    body: options.body === undefined ? undefined : JSON.stringify(options.body),
  });

  const text = await response.text();
  const payload = text ? JSON.parse(text) : null;

  if (!response.ok) {
    const detail = (payload as { detail?: unknown } | null)?.detail;
    if (typeof detail === "object" && detail !== null) {
      const obj = detail as { message?: string };
      throw new ApiError(obj.message ?? "Request failed", response.status);
    }
    throw new ApiError(typeof detail === "string" ? detail : "Request failed", response.status);
  }
  return payload as T;
}

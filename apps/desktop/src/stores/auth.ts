import { create } from "zustand";
import {
  apiRequest,
  onTokenChange,
  restoreSessionWithRefresh,
  setRefreshToken,
  setTokens,
} from "@/lib/api";
import { secureDelete, secureGet, secureSet } from "@/lib/tauri";
import type { AuthResponse, TokenPair, User } from "@/types";

const REFRESH_KEY = "refresh_token";

interface AuthState {
  user: User | null;
  status: "loading" | "anonymous" | "authenticated";
  error: string | null;
  login: (email: string, password: string) => Promise<void>;
  register: (email: string, password: string, fullName: string) => Promise<void>;
  logout: () => Promise<void>;
  bootstrap: () => Promise<void>;
  setUser: (user: User) => void;
  clearError: () => void;
}

function persistTokens(tokens: TokenPair | null) {
  if (tokens?.refresh_token) {
    void secureSet(REFRESH_KEY, tokens.refresh_token);
  } else {
    void secureDelete(REFRESH_KEY);
  }
}

export const useAuthStore = create<AuthState>((set, get) => ({
  user: null,
  status: "loading",
  error: null,

  async login(email, password) {
    set({ error: null });
    try {
      const data = await apiRequest<AuthResponse>("/api/v1/auth/login", {
        method: "POST",
        body: { email, password },
        auth: false,
      });
      setTokens(data.tokens);
      persistTokens(data.tokens);
      set({ user: data.user, status: "authenticated", error: null });
    } catch (error) {
      set({ error: error instanceof Error ? error.message : "Login failed" });
      throw error;
    }
  },

  async register(email, password, fullName) {
    set({ error: null });
    try {
      const data = await apiRequest<AuthResponse>("/api/v1/auth/register", {
        method: "POST",
        body: { email, password, full_name: fullName },
        auth: false,
      });
      setTokens(data.tokens);
      persistTokens(data.tokens);
      set({ user: data.user, status: "authenticated", error: null });
    } catch (error) {
      set({ error: error instanceof Error ? error.message : "Registration failed" });
      throw error;
    }
  },

  async logout() {
    const refreshToken = (await secureGet(REFRESH_KEY)) ?? "";
    if (refreshToken) {
      try {
        await apiRequest("/api/v1/auth/logout", {
          method: "POST",
          body: { refresh_token: refreshToken },
        });
      } catch {
        /* best effort */
      }
    }
    setTokens(null);
    await secureDelete(REFRESH_KEY);
    localStorage.removeItem("yr.device");
    await secureDelete("device_token");
    set({ user: null, status: "anonymous", error: null });
  },

  async bootstrap() {
    onTokenChange((tokens) => persistTokens(tokens));
    const refresh = await secureGet(REFRESH_KEY);
    if (!refresh) {
      set({ status: "anonymous" });
      return;
    }
    setRefreshToken(refresh);
    const ok = await restoreSessionWithRefresh();
    if (!ok) {
      await secureDelete(REFRESH_KEY);
      set({ status: "anonymous" });
      return;
    }
    try {
      const user = await apiRequest<User>("/api/v1/users/me");
      set({ user, status: "authenticated" });
    } catch {
      set({ status: "anonymous" });
    }
  },

  setUser(user) {
    set({ user });
  },

  clearError() {
    set({ error: null });
  },
}));

export function getAuthError(): string | null {
  return useAuthStore.getState().error;
}

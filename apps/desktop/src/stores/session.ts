import { create } from "zustand";
import type { IncomingSessionRequest, RemoteSession, SessionEvent } from "@/types";

interface SessionState {
  incoming: IncomingSessionRequest | null;
  active: RemoteSession | null;
  events: SessionEvent[];
  status: string | null;
  setIncoming: (request: IncomingSessionRequest | null) => void;
  setActive: (session: RemoteSession | null) => void;
  addEvent: (event: SessionEvent) => void;
  setStatus: (status: string | null) => void;
  reset: () => void;
}

export const useSessionStore = create<SessionState>((set) => ({
  incoming: null,
  active: null,
  events: [],
  status: null,
  setIncoming: (incoming) => set({ incoming }),
  setActive: (active) => set({ active }),
  addEvent: (event) => set((state) => ({ events: [...state.events, event].slice(-100) })),
  setStatus: (status) => set({ status }),
  reset: () => set({ incoming: null, active: null, events: [], status: null }),
}));

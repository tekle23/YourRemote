import { create } from "zustand";

export interface SavedDevice {
  uid: string;
  name: string;
  addedAt: string;
}

const KEY = "yr.savedDevices";

function load(): SavedDevice[] {
  const raw = localStorage.getItem(KEY);
  if (!raw) return [];
  try {
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? (parsed as SavedDevice[]) : [];
  } catch {
    return [];
  }
}

function persist(items: SavedDevice[]) {
  localStorage.setItem(KEY, JSON.stringify(items));
}

interface AddressBookState {
  items: SavedDevice[];
  add: (uid: string, name: string) => void;
  remove: (uid: string) => void;
  has: (uid: string) => boolean;
}

export const useAddressBook = create<AddressBookState>((set, get) => ({
  items: load(),
  add: (uid, name) => {
    const existing = get().items.filter((item) => item.uid !== uid);
    const next = [{ uid, name, addedAt: new Date().toISOString() }, ...existing];
    persist(next);
    set({ items: next });
  },
  remove: (uid) => {
    const next = get().items.filter((item) => item.uid !== uid);
    persist(next);
    set({ items: next });
  },
  has: (uid) => get().items.some((item) => item.uid === uid),
}));

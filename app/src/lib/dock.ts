// The panel docked at the right of the main window (`app.dock` entries, docs/readmex-community.md): which entry's
// window shows there, and how wide it is. One at a time; both are remembered on this computer.
import { useSyncExternalStore } from "react";

const OPEN_KEY = "duolo.dock";
const WIDTH_KEY = "duolo.dockWidth";
export const DOCK_MIN_WIDTH = 300;
export const DOCK_MAX_WIDTH = 640;
export const DOCK_DEFAULT_WIDTH = 380;

function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function write(key: string, value: string | null) {
  try {
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key, value);
  } catch {
    // Not remembered: it still holds until Duolo restarts.
  }
}

function clampWidth(width: number) {
  return Math.min(DOCK_MAX_WIDTH, Math.max(DOCK_MIN_WIDTH, Math.round(width)));
}

/** The id of the entry whose window is docked (`<plugin>:app.dock:<entry>`), or null. */
let open: string | null = read(OPEN_KEY);
let width = (() => {
  const saved = Number(read(WIDTH_KEY));
  return saved >= DOCK_MIN_WIDTH && saved <= DOCK_MAX_WIDTH ? saved : DOCK_DEFAULT_WIDTH;
})();
const listeners = new Set<() => void>();

function subscribe(notify: () => void) {
  listeners.add(notify);
  return () => {
    listeners.delete(notify);
  };
}

function changed() {
  listeners.forEach((notify) => notify());
}

export function useDockOpen(): string | null {
  return useSyncExternalStore(subscribe, () => open);
}

export function useDockWidth(): number {
  return useSyncExternalStore(subscribe, () => width);
}

/** Shows `entry`'s window, or hides it when it is the one showing. */
export function toggleDock(entry: string) {
  setDock(open === entry ? null : entry);
}

export function setDock(entry: string | null) {
  if (open === entry) return;
  open = entry;
  write(OPEN_KEY, entry);
  changed();
}

/** `save` once the drag ends, not on every move. */
export function setDockWidth(next: number | null, save: boolean) {
  const w = next === null ? DOCK_DEFAULT_WIDTH : clampWidth(next);
  if (w !== width) {
    width = w;
    changed();
  }
  if (save) write(WIDTH_KEY, String(width));
}

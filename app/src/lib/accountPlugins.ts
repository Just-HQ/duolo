import { listen } from "@tauri-apps/api/event";
import { useSyncExternalStore } from "react";
import { api, type AccountPlugins } from "./api";

let current = { revision: 0, meter: false, tokens: false };
const listeners = new Set<() => void>();

function update(plugins: AccountPlugins) {
  current = { revision: current.revision + 1, ...plugins };
  listeners.forEach((listener) => listener());
}

export async function loadAccountPlugins() {
  await listen<AccountPlugins>("account-plugins-changed", ({ payload }) => update(payload));
  const previous = current;
  const plugins = await api.accountPlugins();
  if (previous === current) update(plugins);
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

/** Key quota consumers by revision so late responses from disabled providers are discarded. */
export function useAccountPlugins() {
  return useSyncExternalStore(subscribe, () => current);
}

// Agent plugins: names and icons. Loaded before the UI shows, and again when the user adds or removes an agent of
// their own in Settings → Agents.

import { useSyncExternalStore } from "react";

import { api, type AgentPlugin } from "./api";

import { bundledPluginEnabled } from "./bundledPlugins";

const plugins = new Map<string, AgentPlugin>();
let revision = 0;
const listeners = new Set<() => void>();

/** Fetches the plugin list. Without it icons show initials, nothing else is affected. */
export async function loadPlugins() {
  const list = await api.agentPlugins();
  plugins.clear();
  for (const plugin of list) plugins.set(plugin.id, plugin);
  revision += 1;
  listeners.forEach((notify) => notify());
}

/** Changes whenever the list was loaded again: a dependency for what is computed from it. */
export function usePluginsRevision() {
  return useSyncExternalStore(
    (notify) => {
      listeners.add(notify);
      return () => { listeners.delete(notify); };
    },
    () => revision,
  );
}

export const pluginOf = (id: string) => plugins.get(id);

/** The built-in plugins that declare the loaded agents (an agent's `package`). */
export function agentPackages(): string[] {
  return [...new Set([...plugins.values()].flatMap((p) => (p.package ? [p.package] : [])))];
}

export function agentEnabled(id: string) {
  const packageId = plugins.get(id)?.package;
  return !packageId || bundledPluginEnabled(packageId);
}

/** Full metadata remains available for accounts, existing sessions, and historical transcripts. */
export const allPlugins = () => [...plugins.values()];

/** 显示名；插件已经不在了时用 id，首字母大写。 */
export const pluginName = (id: string) => plugins.get(id)?.name ?? id.charAt(0).toUpperCase() + id.slice(1);

// Agent plugins: names and icons. Loaded before the UI shows, and again when the user adds or removes an agent of
// their own in Settings → Agents. A remote host has agents of its own: those are loaded when it connects.

import { useSyncExternalStore } from "react";

import { api, type AgentPlugin, type Check } from "./api";

import { bundledPluginEnabled } from "./bundledPlugins";
import { hosts, watchHosts, type HostStatus } from "./hosts";

const plugins = new Map<string, AgentPlugin>();
/** Each remote host's agents, and their checks there (null until they are back). */
const onHosts = new Map<string, { plugins: Map<string, AgentPlugin>; checks: Check[] | null }>();
/** Hosts that couldn't list their agents (a Duolo too old to): their projects are offered this computer's, as before. */
const unlisted = new Set<string>();
/** The latest check asked of each host: an older one coming back later is dropped. */
const checking = new Map<string, number>();
let revision = 0;
const listeners = new Set<() => void>();

function changed() {
  revision += 1;
  listeners.forEach((notify) => notify());
}

/** Fetches the plugin list. Without it icons show initials, nothing else is affected. */
export async function loadPlugins() {
  const list = await api.agentPlugins();
  plugins.clear();
  for (const plugin of list) plugins.set(plugin.id, plugin);
  changed();
}

/** Fetches a remote host's agents, then checks them there without waiting (a few seconds: each one's `--version`). */
export async function loadHostAgents(host: string) {
  let list: AgentPlugin[];
  try {
    list = await api.agentPlugins(host);
  } catch (err) {
    unlisted.add(host);
    changed();
    throw err;
  }
  unlisted.delete(host);
  const known = onHosts.get(host);
  onHosts.set(host, { plugins: new Map(list.map((p) => [p.id, p])), checks: known?.checks ?? null });
  changed();
  const asked = (checking.get(host) ?? 0) + 1;
  checking.set(host, asked);
  api.agentChecks(host).then(
    (found) => {
      if (checking.get(host) !== asked) return;
      const checks = found.map(offHere);
      onHosts.set(host, { plugins: onHosts.get(host)?.plugins ?? new Map(), checks });
      changed();
    },
    (err) => console.error(`${host}: agent checks`, err),
  );
}

/** Loads each remote host's agents when it connects (again); returns how to stop. */
export function followHostAgents(): () => void {
  const loaded = new Map<string, HostStatus>();
  return watchHosts(() => {
    for (const host of hosts()) {
      if (host.status.state !== "connected" || loaded.get(host.id) === host.status) continue;
      loaded.set(host.id, host.status);
      loadHostAgents(host.id).catch((err) => console.error(`${host.id}: agents`, err));
    }
  });
}

/** The agents on `host`, or on this computer without one. */
export const pluginsOn = (host?: string) =>
  host ? [...(onHosts.get(host)?.plugins.values() ?? [])] : [...plugins.values()];

/** Setting an agent up in one click (installing, signing in) runs on this computer: for a host, the command is shown. */
const offHere = (c: Check): Check => ({ ...c, canInstall: false, canUpdate: false, canSignIn: false });
/** This computer's checks as offered for a host that couldn't list its own, kept while they are the same. */
const forUnlisted = new WeakMap<Check[], Check[]>();

/** The agent checks on `host` (null until known), or `local` (this computer's) without one. */
export function checksOn(host: string | undefined, local: Check[] | null): Check[] | null {
  if (!host) return local;
  if (!unlisted.has(host)) return onHosts.get(host)?.checks ?? null;
  if (!local) return null;
  if (!forUnlisted.has(local)) forUnlisted.set(local, local.map(offHere));
  return forUnlisted.get(local)!;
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

/** This computer's plugin of an agent, or else a remote host's (an agent added only there). */
export const pluginOf = (id: string) =>
  plugins.get(id) ?? [...onHosts.values()].map((on) => on.plugins.get(id)).find(Boolean);

/** The built-in plugins that declare the loaded agents (an agent's `package`). */
export function agentPackages(): string[] {
  return [...new Set([...plugins.values()].flatMap((p) => (p.package ? [p.package] : [])))];
}

export function agentEnabled(id: string) {
  const packageId = pluginOf(id)?.package;
  return !packageId || bundledPluginEnabled(packageId);
}

/** A tool that runs a shell command: `Bash`, Duolo's name for one in chat mode, or one the agent of `kind` declares
 *  (here or on a remote host). Without a known agent, one any agent here declares. */
export function isCommandTool(tool: string, kind?: string) {
  const name = tool.toLowerCase();
  const declares = (p: AgentPlugin) => !!p.commandTools?.some((c) => c.toLowerCase() === name);
  const plugin = kind ? pluginOf(kind) : undefined;
  return name === "bash" || (plugin ? declares(plugin) : [...plugins.values()].some(declares));
}

/** Full metadata remains available for accounts, existing sessions, and historical transcripts. */
export const allPlugins = () => [...plugins.values()];

/** 显示名；插件已经不在了时用 id，首字母大写。 */
export const pluginName = (id: string) => pluginOf(id)?.name ?? id.charAt(0).toUpperCase() + id.slice(1);

import { expect, it, vi } from "vitest";
import type { Check } from "./api";
import { setHostStatus } from "./hosts";
import { checksOn, followHostAgents, loadPlugins, pluginName, pluginsOn } from "./plugins";

vi.mock("./api", () => ({
  api: {
    agentPlugins: async (host?: string) =>
      host ? [{ id: "far", name: "Far", custom: true }] : [{ id: "near", name: "Near", custom: false }],
    agentChecks: async () => [
      { kind: "agent", agent: "far", ok: false, canInstall: true, canUpdate: true, canSignIn: true } as Check,
    ],
  },
}));

it("loads a host's agents once it connects, and its checks offer no one-click setup on this computer", async () => {
  await loadPlugins();
  const local = [{ kind: "agent", agent: "near", ok: true } as Check];
  setHostStatus({ id: "wsl:Ubuntu", name: "Ubuntu", status: { state: "connected", os: "linux", arch: "x86_64" } });
  expect(checksOn("wsl:Ubuntu", local)).toBeNull();
  const stop = followHostAgents();
  await vi.waitFor(() => expect(checksOn("wsl:Ubuntu", local)).not.toBeNull());
  stop();
  expect(checksOn(undefined, local)).toBe(local);
  expect(checksOn("wsl:Ubuntu", local)).toEqual([
    expect.objectContaining({ agent: "far", canInstall: false, canUpdate: false, canSignIn: false }),
  ]);
  // Each host's agents apart, while a remote task's agent still has its name.
  expect(pluginsOn().map((p) => p.id)).toEqual(["near"]);
  expect(pluginsOn("wsl:Ubuntu").map((p) => p.id)).toEqual(["far"]);
  expect(pluginName("far")).toBe("Far");
});

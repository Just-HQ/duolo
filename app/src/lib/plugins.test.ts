import { expect, it, vi } from "vitest";
import type { Check } from "./api";
import { setHostStatus } from "./hosts";
import { api } from "./api";
import { checksOn, followHostAgents, loadHostAgents, loadPlugins, pluginName, pluginsOn } from "./plugins";

vi.mock("./api", () => ({
  api: {
    agentPlugins: vi.fn(async (host?: string) => {
      if (host === "ssh:old") throw new Error("unknown method agent_plugins");
      return host ? [{ id: "far", name: "Far", custom: true }] : [{ id: "near", name: "Near", custom: false }];
    }),
    agentChecks: vi.fn(async () => [
      { kind: "agent", agent: "far", ok: false, canInstall: true, canUpdate: true, canSignIn: true } as Check,
    ]),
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

it("offers a host too old to list its agents this computer's, as before", async () => {
  const local = [{ kind: "agent", agent: "near", ok: true } as Check];
  await expect(loadHostAgents("ssh:old")).rejects.toThrow();
  // Without one-click setup, which would act on this computer; the same list each time it is asked.
  expect(checksOn("ssh:old", local)).toEqual([expect.objectContaining({ agent: "near", canInstall: false, canSignIn: false })]);
  expect(checksOn("ssh:old", local)).toBe(checksOn("ssh:old", local));
});

it("keeps a host's latest checks when an older one comes back later", async () => {
  let answerFirst: (checks: Check[]) => void = () => {};
  vi.mocked(api.agentChecks)
    .mockImplementationOnce(() => new Promise((answer) => { answerFirst = answer; }))
    .mockImplementationOnce(async () => [{ kind: "agent", agent: "new", ok: true } as Check]);
  await loadHostAgents("wsl:Debian");
  await loadHostAgents("wsl:Debian");
  await vi.waitFor(() => expect(checksOn("wsl:Debian", null)?.map((c) => c.agent)).toEqual(["new"]));
  answerFirst([{ kind: "agent", agent: "old", ok: true } as Check]);
  await Promise.resolve();
  expect(checksOn("wsl:Debian", null)?.map((c) => c.agent)).toEqual(["new"]);
});

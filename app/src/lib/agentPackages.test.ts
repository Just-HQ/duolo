import { expect, it, vi } from "vitest";
import type { Check } from "./api";
import { agentOptions, defaultChoice } from "./agents";
import { loadBundledPlugins } from "./bundledPlugins";
import { loadPlugins, pluginName } from "./plugins";

const state = vi.hoisted(() => ({ enabled: true, changed: () => {} }));

vi.mock("@tauri-apps/api/event", () => ({
  listen: async (_event: string, callback: () => void) => {
    state.changed = callback;
    return () => {};
  },
}));

vi.mock("./api", () => ({
  api: {
    agentPlugins: async () => [
      { id: "bundled", name: "Bundled", package: "duolo.agent-bundled" },
      { id: "local", name: "Local", package: null },
    ],
    plugins: async () => ({
      plugins: [{ id: "duolo.agent-bundled", enabled: state.enabled, ok: true, origin: "builtin" }],
    }),
  },
}));

it("updates open agent pickers on package changes while keeping historical labels and local adapters", async () => {
  const checks = ["bundled", "local"].map((agent) => ({ agent, kind: "agent", ok: true }) as Check);
  const choices = () => agentOptions(checks).map((a) => a.id);
  await Promise.all([loadBundledPlugins(), loadPlugins()]);
  expect(choices()).toEqual(["bundled", "local"]);
  state.enabled = false;
  state.changed();
  await vi.waitFor(() => expect(choices()).toEqual(["local"]));
  expect(defaultChoice(checks, { writer: "bundled" }).writer).toBe("local");
  expect(pluginName("bundled")).toBe("Bundled");
  state.enabled = true;
  state.changed();
  await vi.waitFor(() => expect(choices()).toEqual(["bundled", "local"]));
});

it("starts with the agent whose desktop app is installed when none is", async () => {
  await Promise.all([loadBundledPlugins(), loadPlugins()]);
  const checks = [
    { agent: "bundled", kind: "agent", ok: false, app: "" },
    { agent: "local", kind: "agent", ok: false, app: "Local Desktop" },
  ] as Check[];
  expect(defaultChoice(checks, { writer: "bundled" }).writer).toBe("local");
  expect(defaultChoice([{ ...checks[0], ok: true }, checks[1]], { writer: "bundled" }).writer).toBe("bundled");
});

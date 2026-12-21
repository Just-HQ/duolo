import { afterEach, expect, it, vi } from "vitest";

import { api, type AgentPlugin } from "./api";
import { isCommandTool, loadPlugins } from "./plugins";

afterEach(() => vi.restoreAllMocks());

it("tells a command by the declaration of the agent that used the tool", async () => {
  const plugin = (id: string, commandTools: string[]) => ({ id, name: id, commandTools }) as unknown as AgentPlugin;
  vi.spyOn(api, "agentPlugins").mockResolvedValue([plugin("runner", ["shell"]), plugin("other", [])]);
  await loadPlugins();
  expect(isCommandTool("shell", "runner")).toBe(true);
  expect(isCommandTool("shell", "other"), "the same name means something else to it").toBe(false);
  expect(isCommandTool("Bash", "other"), "Duolo's own name always counts").toBe(true);
  expect(isCommandTool("shell", "gone"), "an agent not known: any declaration").toBe(true);
  expect(isCommandTool("read", "runner")).toBe(false);
});

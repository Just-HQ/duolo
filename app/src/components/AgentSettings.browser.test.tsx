import { act } from "react";
import { createRoot } from "react-dom/client";
import { page, userEvent } from "@vitest/browser/context";
import { expect, it, vi } from "vitest";

import "../styles.css";
import { api, type AgentPlugin, type LaunchSettings } from "../lib/api";
import { AgentSettings } from "./AgentSettings";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const settings: LaunchSettings = { permission: "full", agentPermissions: {}, agentArgs: {}, agentEnv: {} };

const rovo: AgentPlugin = {
  id: "rovo-dev",
  name: "Rovo Dev",
  icon: null,
  color: null,
  reviews: false,
  chat: false,
  accounts: false,
  permissions: ["full"],
  chatPermissions: [],
  custom: true,
};

it("adds an agent of the user's own, lists it, and removes it on a second click", async () => {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  vi.spyOn(api, "launchSettings").mockResolvedValue(settings);
  const plugins = vi.spyOn(api, "agentPlugins").mockResolvedValue([]);
  const add = vi.spyOn(api, "addAgent").mockImplementation(async () => {
    plugins.mockResolvedValue([rovo]);
    return rovo.id;
  });
  const remove = vi.spyOn(api, "removeAgent").mockImplementation(async () => {
    plugins.mockResolvedValue([]);
  });
  try {
    await act(async () => root.render(<AgentSettings onError={(err) => { throw err; }} />));
    await act(async () => page.getByRole("button", { name: "Add agent" }).element().dispatchEvent(new MouseEvent("click", { bubbles: true })));
    const confirm = page.getByRole("button", { name: "Add", exact: true });
    expect(confirm.element()).toBeDisabled();
    await userEvent.fill(page.getByPlaceholder("Rovo Dev"), "Rovo Dev");
    await userEvent.fill(page.getByPlaceholder("acli rovodev run"), "acli rovodev run");
    await userEvent.fill(page.getByPlaceholder("--yolo"), "--yolo");
    await act(async () => (confirm.element() as HTMLButtonElement).click());
    expect(add).toHaveBeenCalledWith({
      name: "Rovo Dev",
      command: "acli rovodev run",
      prompt: "paste",
      promptFlag: "",
      fullAccess: "--yolo",
    });
    // Listed and opened, with a way to remove it that asks once more.
    expect(div.textContent).toContain("Rovo Dev");
    const removeButton = page.getByRole("button", { name: "Remove" });
    await act(async () => (removeButton.element() as HTMLButtonElement).click());
    expect(remove).not.toHaveBeenCalled();
    await act(async () => (page.getByRole("button", { name: "Click again to remove" }).element() as HTMLButtonElement).click());
    expect(remove).toHaveBeenCalledWith("rovo-dev");
    expect(div.textContent).not.toContain("Rovo Dev");
  } finally {
    act(() => root.unmount());
    div.remove();
    vi.restoreAllMocks();
  }
});

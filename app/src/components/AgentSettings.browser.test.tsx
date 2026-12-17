import { act } from "react";
import { createRoot } from "react-dom/client";
import { page, userEvent } from "@vitest/browser/context";
import { expect, it, vi } from "vitest";

import "../styles.css";
import { api, type AgentPlugin, type LaunchSettings } from "../lib/api";
import { setHostStatus } from "../lib/hosts";
import { loadPlugins } from "../lib/plugins";
import { AgentSettings } from "./AgentSettings";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const settings: LaunchSettings = { permission: "full", agentPermissions: {}, agentArgs: {}, agentEnv: {} };

const mine: AgentPlugin = {
  id: "my-agent",
  name: "My Agent",
  icon: null,
  color: null,
  reviews: false,
  chat: false,
  reviewsReadOnly: false,
  accounts: false,
  permissions: ["full"],
  chatPermissions: [],
  custom: true,
  chatOnly: false,
  botByMessage: false,
  models: false,
};

const click = (element: Element) => act(async () => (element as HTMLButtonElement).click());

it("adds an agent of the user's own, lists it, and removes it on a second click", async () => {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  vi.spyOn(api, "launchSettings").mockResolvedValue(settings);
  const plugins = vi.spyOn(api, "agentPlugins").mockResolvedValue([]);
  const add = vi.spyOn(api, "addAgent").mockImplementation(async () => {
    plugins.mockResolvedValue([mine]);
    return mine.id;
  });
  const remove = vi.spyOn(api, "removeAgent").mockImplementation(async () => {
    plugins.mockResolvedValue([]);
  });
  try {
    await act(async () => root.render(<AgentSettings onError={(err) => { throw err; }} />));
    await act(async () => page.getByRole("button", { name: "Add agent" }).element().dispatchEvent(new MouseEvent("click", { bubbles: true })));
    const confirm = page.getByRole("button", { name: "Add", exact: true });
    expect((confirm.element() as HTMLButtonElement).disabled).toBe(true);
    await userEvent.fill(page.getByPlaceholder("My Agent"), "My Agent");
    await userEvent.fill(page.getByPlaceholder("my-agent --tui"), "my-agent --tui");
    await userEvent.fill(page.getByPlaceholder("--yolo"), "--yolo");
    await act(async () => (confirm.element() as HTMLButtonElement).click());
    expect(add).toHaveBeenCalledWith({
      name: "My Agent",
      command: "my-agent --tui",
      prompt: "paste",
      promptFlag: "",
      fullAccess: "--yolo",
      acp: "",
    }, undefined);
    // Listed and opened, with a way to remove it that asks once more.
    expect(div.textContent).toContain("My Agent");
    const removeButton = page.getByRole("button", { name: "Remove" });
    await act(async () => (removeButton.element() as HTMLButtonElement).click());
    expect(remove).not.toHaveBeenCalled();
    await act(async () => (page.getByRole("button", { name: "Click again to remove" }).element() as HTMLButtonElement).click());
    expect(remove).toHaveBeenCalledWith("my-agent", undefined);
    expect(div.textContent).not.toContain("My Agent");
  } finally {
    act(() => root.unmount());
    div.remove();
    vi.restoreAllMocks();
  }
});

it("adds an agent that only speaks ACP, with no terminal options to fill in", async () => {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  vi.spyOn(api, "launchSettings").mockResolvedValue(settings);
  vi.spyOn(api, "agentPlugins").mockResolvedValue([]);
  const add = vi.spyOn(api, "addAgent").mockResolvedValue("junie");
  try {
    await act(async () => root.render(<AgentSettings onError={(err) => { throw err; }} />));
    await click(page.getByRole("button", { name: "Add agent" }).element());
    await userEvent.fill(page.getByPlaceholder("My Agent"), "Junie");
    // With no terminal command, how the first message is given there doesn't matter.
    expect(div.textContent).not.toContain("First message");
    await userEvent.fill(page.getByPlaceholder("my-agent acp"), "junie --acp=true");
    await click(page.getByRole("button", { name: "Add", exact: true }).element());
    expect(add).toHaveBeenCalledWith(expect.objectContaining({ name: "Junie", command: "", acp: "junie --acp=true" }), undefined);
  } finally {
    act(() => root.unmount());
    div.remove();
    vi.restoreAllMocks();
  }
});

it("lists the ACP Registry, adds one of its agents, and can add it again once removed", async () => {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  vi.spyOn(api, "launchSettings").mockResolvedValue(settings);
  const toy = { ...mine, id: "toy", name: "Toy", chat: true, chatOnly: true };
  const junie = { ...toy, id: "junie", name: "Junie" };
  const plugins = vi.spyOn(api, "agentPlugins").mockResolvedValue([toy]);
  await loadPlugins();
  const listing = { version: "1.0", description: "", website: null, license: null, icon: null };
  vi.spyOn(api, "acpRegistry").mockResolvedValue([
    { ...listing, id: "toy-acp", name: "Toy", via: "npx", added: "toy" },
    { ...listing, id: "junie", name: "Junie", via: "binary", added: null },
    { ...listing, id: "far", name: "Far Away", via: null, added: null },
  ]);
  const add = vi.spyOn(api, "addAcpAgent").mockImplementation(async () => {
    plugins.mockResolvedValue([toy, junie]);
    return "junie";
  });
  vi.spyOn(api, "removeAgent").mockImplementation(async () => {
    plugins.mockResolvedValue([toy]);
  });
  try {
    await act(async () => root.render(<AgentSettings onError={(err) => { throw err; }} />));
    await click(page.getByRole("button", { name: "Browse the ACP Registry" }).element());
    expect(div.textContent).toContain("Already available");
    expect(div.textContent).toContain("Not available for this system");
    // Only Junie can be added: Toy is here already, Far Away has nothing for this system.
    const buttons = page.getByRole("button", { name: "Add", exact: true }).elements();
    expect(buttons).toHaveLength(1);
    await click(buttons[0]);
    expect(add).toHaveBeenCalledWith("junie", undefined);
    expect(page.getByRole("button", { name: "Add", exact: true }).elements()).toHaveLength(0);
    // Removed (it was opened once added): it can be added again from the list still shown.
    await click(page.getByRole("button", { name: "Remove" }).element());
    await click(page.getByRole("button", { name: "Click again to remove" }).element());
    expect(page.getByRole("button", { name: "Add", exact: true }).elements()).toHaveLength(1);
  } finally {
    act(() => root.unmount());
    div.remove();
    vi.restoreAllMocks();
  }
});

it("offers no terminal arguments for an agent that runs only in chat", async () => {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  vi.spyOn(api, "launchSettings").mockResolvedValue(settings);
  vi.spyOn(api, "agentPlugins").mockResolvedValue([{ ...mine, chat: true, chatOnly: true }]);
  try {
    await loadPlugins();
    await act(async () => root.render(<AgentSettings onError={(err) => { throw err; }} />));
    await click([...div.querySelectorAll(".settings-fold-head")].find((b) => b.textContent?.includes("My Agent"))!);
    expect(div.textContent).toContain("Environment variables");
    expect(div.textContent).not.toContain("Extra arguments");
    expect(div.textContent).toContain("It runs only in chat");
  } finally {
    act(() => root.unmount());
    div.remove();
    vi.restoreAllMocks();
  }
});

it("adds and removes agents on a connected remote host, which has agents of its own", async () => {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  vi.spyOn(api, "launchSettings").mockResolvedValue(settings);
  const onHost = { ...mine, id: "far-agent", name: "Far Agent" };
  const plugins = vi.spyOn(api, "agentPlugins").mockImplementation(async (host) => (host ? [] : [mine]));
  vi.spyOn(api, "agentChecks").mockResolvedValue([]);
  const add = vi.spyOn(api, "addAgent").mockImplementation(async () => {
    plugins.mockImplementation(async (host) => (host ? [onHost] : [mine]));
    return onHost.id;
  });
  const remove = vi.spyOn(api, "removeAgent").mockImplementation(async () => {
    plugins.mockImplementation(async (host) => (host ? [] : [mine]));
  });
  try {
    await loadPlugins();
    setHostStatus({ id: "wsl:Ubuntu", name: "Ubuntu", status: { state: "connected", os: "linux", arch: "x86_64" } });
    await act(async () => root.render(<AgentSettings onError={(err) => { throw err; }} />));
    const where = page.getByRole("combobox", { name: "Add agents on" });
    await act(async () => userEvent.selectOptions(where.element(), "wsl:Ubuntu"));
    await click(page.getByRole("button", { name: "Add agent" }).element());
    await userEvent.fill(page.getByPlaceholder("My Agent"), "Far Agent");
    await userEvent.fill(page.getByPlaceholder("my-agent --tui"), "far --tui");
    await click(page.getByRole("button", { name: "Add", exact: true }).element());
    expect(add).toHaveBeenCalledWith(expect.objectContaining({ name: "Far Agent" }), "wsl:Ubuntu");
    // Listed under the host, apart from this computer's agents, and removed there.
    expect(div.textContent).toContain("Added on Ubuntu");
    await click(page.getByRole("button", { name: "Remove" }).element());
    await click(page.getByRole("button", { name: "Click again to remove" }).element());
    expect(remove).toHaveBeenCalledWith("far-agent", "wsl:Ubuntu");
    expect(div.textContent).not.toContain("Far Agent");
  } finally {
    setHostStatus({ id: "wsl:Ubuntu", name: "Ubuntu", status: { state: "stopped" } });
    act(() => root.unmount());
    div.remove();
    vi.restoreAllMocks();
  }
});

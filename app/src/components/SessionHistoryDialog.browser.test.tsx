import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { afterEach, expect, it, vi } from "vitest";

import "../styles.css";
import { App } from "../App";
import { SessionHistoryDialog } from "./SessionHistoryDialog";
import { resetHosts } from "../lib/hosts";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const project = { id: "shop", root: "/shop", name: "Shop", tasks: [], setup: null };
let root: Root;
afterEach(async () => {
  act(() => root.unmount());
  await new Promise((r) => setTimeout(r, 0));
  document.body.innerHTML = "";
  resetHosts();
  clearMocks();
});

async function render() {
  const onImported = vi.fn().mockResolvedValue(undefined);
  root = createRoot(document.body.appendChild(document.createElement("div")));
  await act(async () => root.render(
    <SessionHistoryDialog project="shop" projects={[project]} preferred="writer" repo="/shop/api"
      onProject={vi.fn()} onClose={vi.fn()} onImported={onImported} />,
  ));
  return onImported;
}

it("searches beyond the first page and resumes the selected session in the selected repository", async () => {
  const imported = vi.fn();
  mockIPC((cmd, args) => {
    if (cmd === "history_agents") return [["reader", "Reader"], ["writer", "Writer"]];
    if (cmd === "project_repos") return [{ name: "api", path: "/shop/api" }];
    if (cmd === "session_history") return Array.from({ length: 80 }, (_, i) => ({
      id: "session-" + i, title: "Fix checkout " + i, updated: 1700000000,
    }));
    if (cmd === "import_session") {
      imported(args);
      return 23;
    }
  });
  const onImported = await render();
  expect(document.querySelectorAll(".history-row")).toHaveLength(50);
  const input = document.querySelector("input")!;
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, "SESSION-78");
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
  expect(document.querySelectorAll(".history-row")).toHaveLength(1);
  const resume = document.querySelector<HTMLButtonElement>(".primary")!;
  expect(resume.disabled).toBe(true);
  act(() => document.querySelector<HTMLButtonElement>(".history-row")!.click());
  await act(async () => resume.click());
  expect(imported).toHaveBeenCalledWith({ project: "shop", repo: "/shop/api", kind: "writer", session: "session-78" });
  expect(onImported).toHaveBeenCalledWith(23);
});

it("ignores results from a previously selected agent", async () => {
  let finish!: (result: unknown) => void;
  mockIPC((cmd, args) => {
    if (cmd === "history_agents") return [["reader", "Reader"], ["writer", "Writer"]];
    if (cmd === "project_repos") return [];
    if (cmd === "session_history") {
      if ((args as { kind: string }).kind === "writer") return new Promise((resolve) => { finish = resolve; });
      return [{ id: "reader1", title: "Read invoices", updated: 0 }];
    }
  });
  await render();
  const agent = document.querySelectorAll("select")[1];
  await act(async () => {
    agent.value = "reader";
    agent.dispatchEvent(new Event("change", { bubbles: true }));
  });
  await act(async () => finish([{ id: "wrong", title: "Stale", updated: 0 }]));
  expect(document.body.textContent).toContain("Read invoices");
  expect(document.body.textContent).not.toContain("Stale");
});

it("waits for a delayed remote host-snapshot before opening an imported task", async () => {
  mockWindows("main");
  const baseSnapshot = (tasks: unknown[]) => ({
    projects: [{ id: "shop", root: "/shop", name: "Shop", tasks, setup: null }],
    projectsByRecent: false,
    automations: [],
    automationsProject: null,
    bot: null,
    dispatch: false,
    botProject: null,
    plans: [],
    botAsk: null,
    running: 0,
    needsInput: 0,
  });
  const importedTask = {
    id: 23,
    title: "Imported remote fix",
    prompt: "",
    untitled: false,
    branch: "",
    base: "",
    worktree: "/shop",
    createdAt: 1700000000,
    agents: [
      {
        id: 0,
        kind: "writer",
        name: "Writer",
        role: "writer",
        status: "exited",
        statusSince: 0,
        session: null,
        sessionId: "s-remote",
        surface: "terminal",
        canChat: false,
        canTerminal: true,
        launched: true,
        account: "",
      },
    ],
    reviewer: { name: "Reader", kind: "reader" },
    repo: "",
    canSelfReview: false,
    reviewingSince: null,
    reviewingBase: null,
    reviewProgress: null,
    reviewPreview: [],
    state: "ended",
    resumable: [],
    forkedFrom: null,
    automation: null,
    issue: null,
    permission: "own",
    inPlace: true,
    plan: null,
    diff: null,
    last: "",
    waiting: "",
  };
  let remoteSnapCalls = 0;
  mockIPC((cmd, args) => {
    if (cmd === "snapshot") return { ...baseSnapshot([]), projects: [] };
    if (cmd === "hosts_list") {
      return [{ id: "wsl:Ubuntu", name: "Ubuntu", status: { state: "connected", os: "linux", arch: "x86_64" } }];
    }
    if (cmd === "host_call") {
      const { method } = args as { host: string; method: string };
      if (method === "snapshot") {
        remoteSnapCalls += 1;
        return baseSnapshot([]);
      }
      if (method === "wsl_drive_mounts") return [];
      if (method === "history_agents") return [["writer", "Writer"]];
      if (method === "project_repos") return [];
      if (method === "session_history") return [{ id: "s-remote", title: "Imported remote fix", updated: 1700000000 }];
      if (method === "import_session") return 23;
      if (method === "task_events") return [];
      if (method === "start_agent") return 1;
      if (method === "task_actions") return [];
      return null;
    }
    if (cmd === "plugins") return { plugins: [] };
    if (cmd === "account_plugins") return { tokens: false, usage: false };
    if (cmd === "agent_defaults") return { writer: "writer", reviewer: "reader", permission: "own", surface: "terminal" };
    if (cmd === "task_toolbar") return { hidden: [], order: [] };
    if (cmd === "bot_home") return { patrols: [], recent: [] };
    if (cmd === "system_locale") return "en";
    if (cmd === "settings" || cmd === "launch_settings") return { permission: "own", agentPermissions: {}, agentArgs: {}, agentEnv: {} };
    return [];
  }, { shouldMockEvents: true });

  root = createRoot(document.body.appendChild(document.createElement("div")));
  await act(async () => root.render(<App />));
  await vi.waitFor(() => expect(document.querySelector("[data-project-head]")).not.toBeNull());
  // Open project menu -> Import past session.
  const more = document.querySelector<HTMLButtonElement>("[data-project-head] .project-grid")!;
  await act(async () => more.click());
  const item = [...document.querySelectorAll<HTMLButtonElement>(".context-menu button")].find((b) =>
    b.textContent?.includes("Import"),
  )!;
  await act(async () => item.click());
  await vi.waitFor(() => expect(document.querySelector(".history-row")).not.toBeNull());
  const row = document.querySelector<HTMLButtonElement>(".history-row")!;
  await act(async () => row.click());
  const callsBefore = remoteSnapCalls;
  await act(async () => document.querySelector<HTMLButtonElement>(".session-history .primary")!.click());

  expect(remoteSnapCalls).toBeGreaterThan(callsBefore);
  expect(document.querySelector(".session-history")).toBeNull();
  // Task wasn't in the snapshot yet; delivering host-snapshot later opens it.
  expect(document.querySelector(".topbar-title")).toBeNull();
  await act(async () => {
    await emit("host-snapshot", { host: "wsl:Ubuntu", snapshot: baseSnapshot([importedTask]) });
  });
  await vi.waitFor(() => expect(document.querySelector(".topbar-title")?.textContent).toBe("Imported remote fix"));
});

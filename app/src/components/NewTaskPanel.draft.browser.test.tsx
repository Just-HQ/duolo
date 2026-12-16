import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import "../styles.css";
import type { IssueDraft, Project, Snapshot } from "../lib/api";
import { loadBundledPlugins } from "../lib/bundledPlugins";
import { newTaskDraftKey, readNewTaskDraft, saveNewTaskDraft } from "../lib/newTaskDraft";
import type { Voice } from "../lib/voice";
import { NewTaskPanel } from "./NewTaskPanel";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const project = (id: string): Project => ({ id, name: id, root: `/work/${id}`, setup: null, tasks: [] });
const a = project("a");
const b = project("b");
const snap = { projects: [a, b], botProject: null } as unknown as Snapshot;
const voice = { phase: { kind: "idle" }, ready: false, targetKind: null, levels: [] } as unknown as Voice;
const issue = {
  issue: { number: 42, url: "https://github.com/o/r/issues/42", title: "Login fails" },
  prompt: "Fix the login (#42)",
  branchLabel: "fix-42",
} as IssueDraft;

const roots: Root[] = [];

beforeEach(async () => {
  localStorage.clear();
  // The writer is a plain terminal: no agent to install.
  localStorage.setItem("duolo.lastAgents", JSON.stringify({ writer: "shell" }));
  mockIPC(
    (cmd, args) => {
      if (cmd === "plugins") return { plugins: [], natives: [{ point: "task_sources", native: "github_issues", plugin: "github" }] };
      if (cmd === "project_repos") return [{ name: "", path: `/work/${(args as { project: string }).project}` }];
      if (cmd === "agent_defaults") return { writer: "shell", reviewer: "", surface: "terminal" };
      if (cmd === "branches") return [];
      return undefined;
    },
    { shouldMockEvents: true },
  );
  await loadBundledPlugins();
});

afterEach(() => {
  act(() => roots.splice(0).forEach((r) => r.unmount()));
  document.body.innerHTML = "";
  clearMocks();
});

async function open(onCreate: () => Promise<boolean> = async () => true, at = "a") {
  const host = document.body.appendChild(document.createElement("div"));
  const root = createRoot(host);
  roots.push(root);
  await act(async () =>
    root.render(
      <NewTaskPanel
        snap={snap}
        project={at}
        voice={voice}
        setVoiceTarget={() => {}}
        env={null}
        defaults={null}
        onRefreshEnv={() => {}}
        onCreate={onCreate}
        onAddProject={() => {}}
        onError={() => {}}
        onClose={() => {}}
      />,
    ),
  );
  // Its repos are read.
  await act(async () => await new Promise((r) => setTimeout(r, 20)));
  return host;
}

const input = (host: HTMLElement) => host.querySelector<HTMLTextAreaElement>(".new-task-input")!;
const chip = (host: HTMLElement) => host.querySelector(".issue-chip")?.textContent ?? null;
const text = (p: Project) => readNewTaskDraft(newTaskDraftKey(p))?.text ?? null;

function type(host: HTMLElement, value: string) {
  const el = input(host);
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(el, value);
    el.dispatchEvent(new Event("input", { bubbles: true }));
  });
}

async function pick(host: HTMLElement, name: string) {
  const chips = [...host.querySelectorAll<HTMLButtonElement>(".chip")];
  act(() => chips.find((c) => c.textContent === "a" || c.textContent === "b")!.click());
  const item = [...host.querySelectorAll<HTMLButtonElement>(".menu-item")].find((m) => m.textContent?.includes(name));
  act(() => item!.click());
  await act(async () => await new Promise((r) => setTimeout(r, 20)));
}

describe("new task panel draft", () => {
  it("comes back when the panel opens again", async () => {
    let host = await open();
    type(host, "Fix the login page");
    act(() => roots.pop()!.unmount());
    host = await open();
    expect(input(host).value).toBe("Fix the login page");
    expect(input(host).selectionStart).toBe("Fix the login page".length);
  });

  it("shows the other project's own draft when switching, keeping both", async () => {
    saveNewTaskDraft(newTaskDraftKey(b), { text: "B request" });
    const host = await open();
    await pick(host, "b");
    expect(input(host).value).toBe("B request");
    expect(text(b)).toBe("B request");

    type(host, "B request, more");
    saveNewTaskDraft(newTaskDraftKey(a), { text: "A request" });
    await pick(host, "a");
    expect(input(host).value).toBe("A request");
    await pick(host, "b");
    expect(input(host).value).toBe("B request, more");
    expect(text(a)).toBe("A request");
    expect(text(b)).toBe("B request, more");
  });

  it("takes what's written to a project with nothing written", async () => {
    const host = await open();
    type(host, "A request");
    await pick(host, "b");
    expect(input(host).value).toBe("A request");
    expect(text(a)).toBeNull();
    expect(text(b)).toBe("A request");
  });

  it("keeps the issue it was filled from", async () => {
    saveNewTaskDraft(newTaskDraftKey(a), { text: issue.prompt, issue: { repo: "/work/a", draft: issue, filled: issue.prompt } });
    const host = await open();
    expect(input(host).value).toBe(issue.prompt);
    expect(chip(host)).toContain("#42");
  });

  it("drops an issue it can't read, keeping the text", async () => {
    localStorage.setItem(
      "duolo.newTaskDrafts",
      JSON.stringify({ [newTaskDraftKey(a)]: { text: "Fix it", issue: { repo: "/work/a", filled: "Fix it", draft: { prompt: "Fix it" } } } }),
    );
    const host = await open();
    expect(input(host).value).toBe("Fix it");
    expect(chip(host)).toBeNull();
  });

  it("isn't another project's that had the same id", async () => {
    saveNewTaskDraft(newTaskDraftKey({ id: "a", root: "/old/a" }), { text: "Old request" });
    const host = await open();
    expect(input(host).value).toBe("");
  });

  it("comes back with its issue to a panel opened while creating failed", async () => {
    saveNewTaskDraft(newTaskDraftKey(a), { text: issue.prompt, issue: { repo: "/work/a", draft: issue, filled: issue.prompt } });
    let fail!: () => void;
    const onCreate = vi.fn(() => new Promise<boolean>((resolve) => (fail = () => resolve(false))));
    const first = await open(onCreate);
    act(() => {
      input(first).focus();
      input(first).dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    });
    expect(onCreate).toHaveBeenCalledTimes(1);
    expect(text(a)).toBeNull();

    const second = await open();
    expect(input(second).value).toBe("");
    await act(async () => fail());
    expect(input(second).value).toBe(issue.prompt);
    expect(chip(second)).toContain("#42");
    expect(readNewTaskDraft(newTaskDraftKey(a))?.issue?.draft.issue.number).toBe(42);
  });
});

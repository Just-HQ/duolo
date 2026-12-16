import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import "../styles.css";
import type { IssueDraft, Project, Snapshot } from "../lib/api";
import { loadBundledPlugins } from "../lib/bundledPlugins";
import { newTaskDraftKey, readNewTaskDraft, saveNewTaskDraft, type NewTaskDraft } from "../lib/newTaskDraft";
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
/** How long project `a`'s repos take to arrive. */
let slowA = 0;
/** Project `a`'s repos (one shows no repo menu). */
let reposA: string[] = [];

beforeEach(async () => {
  slowA = 0;
  reposA = ["/work/a"];
  localStorage.clear();
  // The writer is a plain terminal: no agent to install.
  localStorage.setItem("duolo.lastAgents", JSON.stringify({ writer: "shell" }));
  mockIPC(
    async (cmd, args) => {
      if (cmd === "plugins") return { plugins: [], natives: [{ point: "task_sources", native: "github_issues", plugin: "github" }] };
      if (cmd === "project_repos") {
        const id = (args as { project: string }).project;
        if (id === "a" && slowA) await new Promise((r) => setTimeout(r, slowA));
        if (id === "a") return reposA.map((path) => ({ name: path.split("/").pop(), path }));
        return [{ name: "", path: `/work/${id}` }];
      }
      if (cmd === "add_repo") {
        reposA = [...reposA, "/work/a/new"];
        return "/work/a/new";
      }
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
const save = (p: Project, draft: Omit<NewTaskDraft, "project">) => saveNewTaskDraft({ project: newTaskDraftKey(p), ...draft });
const saved = () => {
  const draft = readNewTaskDraft();
  return draft && { ...draft, project: draft.project.split("\n")[0] };
};
const enter = (host: HTMLElement) =>
  act(() => {
    input(host).focus();
    input(host).dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  });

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

  it("comes back only for its project, and stays until something is written there", async () => {
    save(b, { text: "B request" });
    let host = await open();
    expect(input(host).value).toBe("");
    act(() => roots.pop()!.unmount());
    expect(saved()?.text).toBe("B request");

    host = await open(undefined, "b");
    expect(input(host).value).toBe("B request");
    act(() => roots.pop()!.unmount());

    host = await open();
    type(host, "A request");
    expect(saved()).toMatchObject({ project: "a", text: "A request" });
  });

  it("isn't taken by a task made in another project", async () => {
    save(b, { text: "B request" });
    const host = await open();
    enter(host);
    await act(async () => {});
    expect(saved()).toMatchObject({ project: "b", text: "B request" });
  });

  it("stays as it is when the project is switched, and is then for that project", async () => {
    const onCreate = vi.fn(async () => true);
    const host = await open(onCreate);
    type(host, "A request");
    await pick(host, "b");
    expect(input(host).value).toBe("A request");
    expect(saved()).toMatchObject({ project: "b", text: "A request" });
    await pick(host, "a");
    expect(saved()).toMatchObject({ project: "a", text: "A request" });
  });

  it("keeps the issue it was filled from", async () => {
    save(a, { text: issue.prompt, issue: { repo: "/work/a", draft: issue, filled: issue.prompt } });
    const onCreate = vi.fn(async () => true);
    const host = await open(onCreate);
    expect(input(host).value).toBe(issue.prompt);
    expect(chip(host)).toContain("#42");
    enter(host);
    expect(onCreate.mock.calls[0]).toMatchObject(["a", issue.prompt, { repo: "/work/a", issue: issue.issue }]);
  });

  it("isn't another project's that had the same id", async () => {
    saveNewTaskDraft({ project: newTaskDraftKey({ id: "a", root: "/old/a" }), text: "Old request" });
    const host = await open();
    expect(input(host).value).toBe("");
  });

  it("is gone once the task is made, and back when making it failed", async () => {
    let host = await open(async () => true);
    type(host, "Fix the login page");
    enter(host);
    await act(async () => {});
    expect(saved()).toBeNull();
    act(() => roots.pop()!.unmount());

    host = await open(async () => false);
    type(host, "Fix the login page");
    enter(host);
    await act(async () => {});
    expect(saved()).toMatchObject({ project: "a", text: "Fix the login page" });
  });

  it("doesn't pick a repo added in a project left before its list arrived", async () => {
    reposA = ["/work/a/x", "/work/a/y"];
    const onCreate = vi.fn(async () => true);
    const host = await open(onCreate);
    const chip = (label: string) => [...host.querySelectorAll<HTMLButtonElement>(".chip")].find((c) => c.textContent === label)!;
    act(() => chip("x").click());
    act(() => [...host.querySelectorAll<HTMLButtonElement>(".menu-item")].pop()!.click());
    const name = host.querySelector<HTMLInputElement>(".menu-search input")!;
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(name, "new");
      name.dispatchEvent(new Event("input", { bubbles: true }));
    });
    slowA = 100;
    await act(async () => name.form!.requestSubmit());
    await pick(host, "b");
    await act(async () => await new Promise((r) => setTimeout(r, 150)));
    enter(host);
    expect(onCreate.mock.calls[0]).toMatchObject(["b", "", { repo: "/work/b" }]);
  });

  it("uses the repo of the project picked, whatever arrives late", async () => {
    slowA = 100;
    const onCreate = vi.fn(async () => true);
    const host = await open(onCreate);
    await pick(host, "b");
    await act(async () => await new Promise((r) => setTimeout(r, 150)));
    enter(host);
    expect(onCreate.mock.calls[0]).toMatchObject(["b", "", { repo: "/work/b" }]);
  });
});

import { act, useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { clearMocks, mockIPC, mockConvertFileSrc } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import "../styles.css";
import { api, type Image, type IssueDraft, type Project, type Snapshot, type Surface } from "../lib/api";
import { dropImages } from "../lib/images";
import { loadPlugins } from "../lib/plugins";
import { loadBundledPlugins } from "../lib/bundledPlugins";
import { newTaskDraftKey, openTaskPanel, readNewTaskDraft, saveNewTaskDraft, type NewTaskDraft } from "../lib/newTaskDraft";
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

afterEach(async () => {
  await act(async () => roots.splice(0).forEach((r) => r.unmount()));
  document.body.innerHTML = "";
  clearMocks();
  vi.restoreAllMocks();
});

async function open(onCreate: () => Promise<boolean> = async () => true, at = "a") {
  const host = document.body.appendChild(document.createElement("div"));
  const root = createRoot(host);
  roots.push(root);
  function Panel() {
    const [selected, select] = useState(at);
    return (
      <NewTaskPanel
        snap={snap}
        project={selected}
        onProjectChange={select}
        voice={voice}
        setVoiceTarget={() => {}}
        env={null}
        defaults={null}
        onRefreshEnv={() => {}}
        onCreate={onCreate}
        onAddProject={() => {}}
        onError={() => {}}
        onClose={() => {}}
      />
    );
  }
  await act(async () => root.render(<Panel />));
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

async function draftPanel() {
  mockConvertFileSrc("macos");
  localStorage.setItem("duolo.lastAgents", JSON.stringify({ writer: "demo" }));
  vi.spyOn(api, "agentPlugins").mockResolvedValue([
    { id: "demo", name: "Demo", chat: true, models: true } as Awaited<ReturnType<typeof api.agentPlugins>>[number],
  ]);
  await loadPlugins();
  let auto = "a";
  let surface: Surface = "terminal";
  const accounts = vi.spyOn(api, "agentAccounts").mockImplementation(async () => ["a", "b"].map((id) => ({
    id, source: "duolo" as const, email: id + "@example.org", signedIn: true, chosen: id === auto,
  })));
  vi.spyOn(api, "agentUsage").mockResolvedValue([]);
  const models = vi.spyOn(api, "agentModels").mockImplementation(async (_, account) => ({
    account: account ?? auto, models: [{ id: "for-" + (account ?? auto) }, { id: "custom" }],
    terminal: true, checkedAt: 1, canList: true, stale: false,
  }));
  for (const id of ["a", "b"]) {
    localStorage.setItem("duolo.lastModel." + JSON.stringify(["demo", id]), JSON.stringify({ id: "for-" + id, typed: false }));
  }
  vi.spyOn(api, "agentDefaults").mockImplementation(async () => ({ surface, writer: "demo", reviewer: "" }));
  const host = document.body.appendChild(document.createElement("div"));
  const root = createRoot(host);
  roots.push(root);
  const create = vi.fn().mockResolvedValue(true);
  const addProject = vi.fn();
  let panel = openTaskPanel(null, snap.projects, "a", null, 1)!;
  const draw = async (visible: boolean, project = "a") => {
    panel = visible ? openTaskPanel(panel, snap.projects, project, null, panel.key + 1)! : { ...panel, visible: false };
    await act(async () => root.render(
      <NewTaskPanel key={panel.key} visible={panel.visible} snap={snap} project={panel.project} voice={voice} onProjectChange={() => {}}
        setVoiceTarget={() => {}} env={null} defaults={null} onRefreshEnv={() => {}}
        onCreate={create} onAddProject={addProject} onError={() => {}} onClose={() => {}} />,
    ));
  };
  const click = async (selector: string) => act(async () => host.querySelector<HTMLButtonElement>(selector)!.click());
  await draw(true);
  type(host, "Keep this draft");
  return {
    host, create, draw, click, addProject, models,
    changeAuto() {
      auto = "b";
      accounts.mockImplementation(() => new Promise(() => {}));
    },
    changeSurface() { surface = "chat"; },
  };
}

describe("new task panel draft", () => {
  it("uses the new Auto account even when sign-in checks are slow", async () => {
    const { host, create, draw, changeAuto, click } = await draftPanel();
    await click(".model-picker .chip");
    await click(".model-picker .menu-item:last-child");
    await draw(false);
    await draw(true);
    expect(host.querySelector(".model-picker .chip")?.textContent).toContain("custom");
    await draw(false);
    changeAuto();
    await draw(true);
    expect(host.querySelector(".model-picker .chip")?.textContent).toContain("for-b");
    enter(host);
    await act(async () => {});
    expect(create.mock.calls[0][2]).toMatchObject({ account: null, model: "for-b" });
  });

  it("never submits the previous owner's choice while Auto is resolving or if the lookup fails", async () => {
    const { host, create, draw, changeAuto, models } = await draftPanel();
    await draw(false);
    changeAuto();
    let fail!: () => void;
    models.mockImplementationOnce(() => new Promise((_, reject) => { fail = () => reject(new Error("offline")); }));
    await draw(true);
    enter(host);
    expect(create).not.toHaveBeenCalled();
    await act(async () => fail());
    enter(host);
    await act(async () => {});
    expect(create.mock.calls[0][2].model).toBeNull();
  });

  it("refreshes an implicit mode and submits the displayed mode", async () => {
    const { host, create, draw, changeSurface } = await draftPanel();
    await draw(false);
    changeSurface();
    await draw(true);
    expect(host.querySelector(".segmented button:last-child")?.classList.contains("is-on")).toBe(true);
    enter(host);
    await act(async () => {});
    expect(create.mock.calls[0][2].surface).toBe("chat");
  });

  it("waits for refreshed repos and keeps an explicitly selected mode", async () => {
    const { host, create, draw, changeSurface, click } = await draftPanel();
    await click(".segmented button:first-child");
    await draw(false);
    changeSurface();
    reposA = ["/work/a/new"];
    slowA = 100;
    await draw(true);
    enter(host);
    expect(create).not.toHaveBeenCalled();
    await act(async () => await new Promise((r) => setTimeout(r, 150)));
    enter(host);
    await act(async () => {});
    expect(create.mock.calls[0][2]).toMatchObject({ repo: "/work/a/new", surface: "terminal" });
  });

  it.each(["project picker", "hidden panel"])("keeps the draft and attachments on a new repo from the %s", async (from) => {
    const { host, create, draw, click, addProject } = await draftPanel();
    const image = { id: "image-000000000001", mime: "image/png" } as Image;
    vi.spyOn(api, "saveImageFile").mockResolvedValue(image);
    const discard = vi.spyOn(api, "discardImage").mockImplementation(() => {});
    await act(async () => { dropImages(["diagram.png"]); });
    await click(".account-picker:not(.model-picker) .chip");
    await click(".account-picker:not(.model-picker) .menu-item:last-child");
    await click(".model-picker .chip");
    await click(".model-picker .menu-item:last-child");
    await click(".segmented button:last-child");
    if (from === "hidden panel") {
      await draw(false);
    } else {
      await click(".new-task-where .chip");
      await click(".new-task-where .menu-foot .menu-item");
      expect(addProject).toHaveBeenCalledOnce();
    }
    await draw(true, "b");
    expect(input(host).value).toBe("Keep this draft");
    expect(host.querySelector(".draft-image img")).toBeTruthy();
    expect(discard).not.toHaveBeenCalled();
    enter(host);
    await act(async () => {});
    expect(create.mock.calls[0]).toMatchObject(["b", "Keep this draft", {
      repo: "/work/b", account: "b", model: "custom", surface: "chat", images: [image],
    }]);
  });

  it("keeps the mounted form and in-flight images while hidden and after a failed creation", async () => {
    mockConvertFileSrc("macos");
    localStorage.setItem("duolo.lastAgents", JSON.stringify({ writer: "demo" }));
    vi.spyOn(api, "agentPlugins").mockResolvedValue([{ id: "demo", name: "Demo", chat: true, models: true } as Awaited<ReturnType<typeof api.agentPlugins>>[number]]);
    await loadPlugins();
    vi.spyOn(api, "agentAccounts").mockResolvedValue(["a", "b"].map((id) => ({
      id, source: "duolo", email: id + "@example.com", signedIn: true, chosen: id === "a",
    })));
    vi.spyOn(api, "agentUsage").mockResolvedValue([]);
    vi.spyOn(api, "agentModels").mockResolvedValue({
      account: "a", models: [{ id: "fast" }], terminal: true, checkedAt: 1, canList: true, stale: false,
    });
    const discard = vi.spyOn(api, "discardImage").mockImplementation(() => {});
    let finish!: (image: Image) => void;
    vi.spyOn(api, "saveImageFile").mockImplementation(() => new Promise((resolve) => { finish = resolve; }));
    const host = document.body.appendChild(document.createElement("div"));
    const root = createRoot(host);
    roots.push(root);
    const create = vi.fn().mockResolvedValueOnce(false).mockResolvedValue(true);
    const target = vi.fn();
    const close = vi.fn();
    const draw = async (visible: boolean, key = 1) => {
      await act(async () => root.render(
        <NewTaskPanel key={key} visible={visible} snap={snap} project="a" onProjectChange={() => {}} voice={voice}
          setVoiceTarget={target} env={null} defaults={null} onRefreshEnv={() => {}}
          onCreate={create} onAddProject={() => {}} onError={() => {}} onClose={close} />,
      ));
    };
    const click = async (selector: string) => act(async () => host.querySelector<HTMLButtonElement>(selector)!.click());
    const account = ".account-picker:not(.model-picker)";
    await draw(true);
    type(host, "Keep this");
    act(() => input(host).dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", keyCode: 229, bubbles: true })));
    expect(create).not.toHaveBeenCalled();
    act(() => input(host).dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", keyCode: 229, bubbles: true })));
    expect(close).not.toHaveBeenCalled();
    await click(".segmented button:last-child");
    await click(account + " .chip");
    await click(account + " .menu-item:last-child");
    await click(".model-picker .chip");
    await click(".model-picker .menu-item:last-child");
    await click(".branch-chip");
    const branch = host.querySelector<HTMLInputElement>(".branch-input")!;
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(branch, "custom-branch");
      branch.dispatchEvent(new Event("input", { bubbles: true }));
    });
    act(() => branch.blur());
    act(() => { expect(dropImages(["diagram.png"])).toBe(true); });
    act(() => input(host).dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
    expect(close).toHaveBeenCalledOnce();
    await draw(false);
    expect(host.querySelector(".scrim")).toBeNull();
    expect(target).toHaveBeenLastCalledWith(null);
    expect(dropImages(["other.png"])).toBe(false);
    const image = { id: "image-000000000001", mime: "image/png" } as Image;
    await act(async () => finish(image));
    await draw(true);
    expect(input(host).value).toBe("Keep this");
    expect(document.activeElement).toBe(input(host));
    expect(host.querySelector(".draft-image img")).toBeTruthy();
    expect(host.querySelector(".model-picker .chip")?.textContent).toContain("fast");
    enter(host);
    await act(async () => {});
    expect(create.mock.calls[0]).toMatchObject(["a", "Keep this", {
      account: "b", model: "fast", surface: "chat", images: [image], branch: "custom-branch",
    }]);
    expect(host.querySelector(".draft-image img")).toBeTruthy();
    expect(discard).not.toHaveBeenCalled();
    enter(host);
    await act(async () => {});
    expect(create.mock.calls[1]).toEqual(create.mock.calls[0]);
    await draw(true, 2);
    expect(input(host).value).toBe("");
    expect(host.querySelector(".draft-image")).toBeNull();
    expect(host.querySelector(".model-picker .chip")?.textContent).toContain("Default");
    await click(account + " .chip");
    await click(account + " .menu-item:last-child");
    expect(host.querySelector(".model-picker .chip")?.textContent).toContain("fast");
    await click(".model-picker .chip");
    await click(".model-picker .menu-item");
    enter(host);
    await act(async () => {});
    await draw(true, 3);
    await click(account + " .chip");
    await click(account + " .menu-item:last-child");
    expect(host.querySelector(".model-picker .chip")?.textContent).toContain("Default");
    expect(discard).not.toHaveBeenCalled();
  });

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
    await act(async () => {});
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
    await act(async () => {});
    expect(onCreate.mock.calls[0]).toMatchObject(["b", "", { repo: "/work/b" }]);
  });

  it("uses the repo of the project picked, whatever arrives late", async () => {
    slowA = 100;
    const onCreate = vi.fn(async () => true);
    const host = await open(onCreate);
    await pick(host, "b");
    await act(async () => await new Promise((r) => setTimeout(r, 150)));
    enter(host);
    await act(async () => {});
    expect(onCreate.mock.calls[0]).toMatchObject(["b", "", { repo: "/work/b" }]);
  });
});

import { act, StrictMode, useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import type { ProjectAdder } from "../lib/projects";
import { AddProject } from "./AddProject";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let host: HTMLElement;
const added = vi.fn();
const create = vi.fn();
const clone = vi.fn();
const adder = {
  repos: [], hostChoices: [], host: null, wslOffer: null, busy: false, cloning: null,
  create, clone, choose: vi.fn(), add: vi.fn(), setHost: vi.fn(), cancelClone: vi.fn(),
  answerWslOffer: vi.fn(), dismissWslOffer: vi.fn(),
} satisfies ProjectAdder;

function Window() {
  const [visible, show] = useState(false);
  return (
    <>
      <button id="open" onClick={() => show(true)}>Open</button>
      <AddProject adder={adder} visible={visible} onClose={() => show(false)} onAdded={(id) => {
        added(id);
        show(false);
      }} />
    </>
  );
}

beforeEach(async () => {
  mockIPC(async (cmd) => {
    if (cmd === "projects_home") return "/work";
    if (cmd === "plugin:dialog|open") return "/custom";
    throw new Error(cmd);
  });
  host = document.body.appendChild(document.createElement("div"));
  root = createRoot(host);
  await act(async () => root.render(<StrictMode><Window /></StrictMode>));
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  clearMocks();
  vi.clearAllMocks();
});

const input = () => host.querySelector("input")!;
async function click(selector: string) {
  await act(async () => host.querySelector<HTMLElement>(selector)!.click());
}
function type(value: string) {
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input(), value);
    input().dispatchEvent(new Event("input", { bubbles: true }));
  });
}
function key(key: string, init: KeyboardEventInit = {}) {
  const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init });
  act(() => { input().dispatchEvent(event); });
  return event;
}
const folder = ".add-option:nth-child(2)";
const github = ".add-option:nth-child(3)";

it("keeps the folder and location across dismissal and failure, then clears them after success", async () => {
  const open = host.querySelector<HTMLElement>("#open")!;
  open.focus();
  await click("#open");
  await click(folder);
  type("notes");
  await click(".link-btn");
  key("Escape", { isComposing: true });
  key("Escape", { keyCode: 229 });
  expect(key("Enter", { keyCode: 229 }).defaultPrevented).toBe(true);
  expect(input().value).toBe("notes");
  key("Escape");
  expect(host.querySelector(".scrim")).toBeNull();
  expect(document.activeElement).toBe(open);

  await click("#open");
  expect(document.activeElement).toBe(input());
  expect(input().value).toBe("notes");
  expect(host.textContent).toContain("/custom/notes");
  create.mockResolvedValueOnce(null).mockResolvedValueOnce("id");
  await click("[type=submit]");
  expect(create).toHaveBeenCalledWith("notes", "/custom");
  expect(input().value).toBe("notes");
  await click("[type=submit]");
  expect(added).toHaveBeenCalledWith("id");
  expect(host.querySelector(".scrim")).toBeNull();
  await click("#open");
  expect(input()).toBeNull();
  await click(folder);
  expect(input().value).toBe("");
  expect(host.textContent).toContain("/work");
});

it("keeps each form when switching tabs and preserves the clone URL after an outside click", async () => {
  await click("#open");
  await click(folder);
  type("notes");
  await click(github);
  const url = "https://example.org/team/repo.git";
  type(url);
  const outside = host.querySelector<HTMLElement>(".scrim")!;
  act(() => {
    input().dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
    outside.click();
  });
  expect(input().value).toBe(url);
  act(() => {
    outside.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
    outside.click();
  });
  expect(host.querySelector(".scrim")).toBeNull();
  await click("#open");
  expect(input().value).toBe(url);
  await click(folder);
  expect(input().value).toBe("notes");
  await click(github);
  clone.mockResolvedValueOnce(null);
  await click("[type=submit]");
  expect(clone).toHaveBeenCalledWith(url);
  expect(input().value).toBe(url);
});

it("keeps clone cancellation accessible on Escape and when the welcome page remounts", async () => {
  const draw = async (busy: boolean, key = 1) => {
    const cloning = busy ? { phase: "connecting" as const, percent: null, detail: "" } : null;
    await act(async () => root.render(<AddProject key={key} adder={{ ...adder, busy, cloning }} onAdded={added} />));
  };
  await draw(false);
  await click(github);
  type("https://example.org/team/repo.git");
  await draw(true);
  key("Escape");
  expect(host.querySelector(".clone-progress button")).toBeTruthy();
  await draw(true, 2);
  await click(".clone-progress button");
  expect(adder.cancelClone).toHaveBeenCalledOnce();
});

it("finishes a pending clone in the reopened dialog", async () => {
  let finish!: (id: string) => void;
  clone.mockImplementationOnce(() => new Promise<string>((resolve) => { finish = resolve; }));
  const first = vi.fn();
  const reopened = vi.fn();
  function Dialog() {
    const [visible, show] = useState(true);
    const [again, reopen] = useState(false);
    return <>
      <button id="open" onClick={() => { reopen(true); show(true); }}>Open</button>
      <AddProject adder={adder} visible={visible} onClose={() => show(false)} onAdded={(id) => {
        (again ? reopened : first)(id);
        show(false);
      }} />
    </>;
  }
  await act(async () => root.render(<Dialog />));
  await click(github);
  type("https://example.org/team/repo.git");
  await click("[type=submit]");
  key("Escape");
  expect(host.querySelector(".scrim")).toBeNull();
  await click("#open");
  await act(async () => finish("repo"));
  expect(first).not.toHaveBeenCalled();
  expect(reopened).toHaveBeenCalledWith("repo");
  expect(host.querySelector(".scrim")).toBeNull();
});

it("finishes a clone in the background if the dialog stays hidden", async () => {
  let finish!: (id: string) => void;
  clone.mockImplementationOnce(() => new Promise<string>((resolve) => { finish = resolve; }));
  await click("#open");
  await click(github);
  type("https://example.org/team/repo.git");
  await click("[type=submit]");
  key("Escape");
  await act(async () => finish("repo"));
  expect(added).toHaveBeenCalledWith("repo");
  expect(host.querySelector(".scrim")).toBeNull();
});

it("ignores an earlier request once another addition has started", async () => {
  let first!: (id: string) => void;
  let second!: (id: string) => void;
  adder.choose.mockImplementationOnce(() => new Promise<string>((resolve) => { first = resolve; }))
    .mockImplementationOnce(() => new Promise<string>((resolve) => { second = resolve; }));
  await click("#open");
  await click(".add-option");
  await click(".add-option");
  await act(async () => first("old"));
  expect(added).not.toHaveBeenCalled();
  expect(host.querySelector(".scrim")).toBeTruthy();
  await act(async () => second("new"));
  expect(added).toHaveBeenCalledWith("new");
});

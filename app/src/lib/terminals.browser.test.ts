import { expect, it, vi } from "vitest";
import "../styles.css";
import { api } from "./api";
import { attach, closeShell, disposeTask, inputBlock, mount, terminalFor } from "./terminals";

it("keeps terminal output but defers input decorations while detached or hidden", async () => {
  const ref = { task: 12, agent: 0 };
  const host = document.body.appendChild(document.createElement("div"));
  const entry = terminalFor(ref)!;
  const write = (text: string) => new Promise<void>((resolve) => entry.term.write(text, resolve));
  const frame = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
  const rule = "─".repeat(30);
  const prompt = rule + "\r\ninput\r\n" + rule + "\x1b[A";
  const original = Object.getOwnPropertyDescriptor(document, "hidden");
  let hidden = false;
  Object.defineProperty(document, "hidden", { configurable: true, get: () => hidden });
  const visibility = (value: boolean) => {
    hidden = value;
    document.dispatchEvent(new Event("visibilitychange"));
  };
  let unmount = mount(ref, host);
  try {
    await frame();
    unmount();
    await write(prompt);
    await frame();
    expect(entry.term.buffer.active.getLine(1)?.translateToString(true)).toBe("input");
    expect(entry.paintFrame).toBeNull();
    expect(inputBlock(ref)).toBeNull();
    unmount = mount(ref, host);
    await frame();
    expect(inputBlock(ref)).not.toBeNull();
    visibility(true);
    await write("\x1b[2J\x1b[Hnew output");
    await frame();
    expect(inputBlock(ref)).not.toBeNull();
    visibility(false);
    await frame();
    expect(inputBlock(ref)).toBeNull();
    expect(entry.term.buffer.active.getLine(0)?.translateToString(true)).toBe("new output");
  } finally {
    if (original) Object.defineProperty(document, "hidden", original);
    else Reflect.deleteProperty(document, "hidden");
    unmount();
    disposeTask(ref.task);
    host.remove();
  }
});

it("does not recreate or reconnect a closed shell when a stale snapshot remounts its tab", async () => {
  const ref = { task: 13, agent: 1 };
  const host = document.body.appendChild(document.createElement("div"));
  const close = vi.spyOn(api, "closeShell").mockResolvedValue(undefined);
  const connect = vi.spyOn(api, "attach").mockResolvedValue(undefined);
  let unmount = mount(ref, host);
  const entry = terminalFor(ref)!;
  const dispose = vi.spyOn(entry.term, "dispose");
  try {
    await attach(ref, 4);
    await closeShell(ref.task, ref.agent);
    await attach(ref, 5);
    expect(connect).toHaveBeenCalledTimes(1);
    expect(dispose).not.toHaveBeenCalled();
    unmount();
    expect(dispose).toHaveBeenCalledTimes(1);
    unmount = mount(ref, host);
    await attach(ref, 4);
    expect(connect).toHaveBeenCalledTimes(1);
    expect(host.childElementCount).toBe(0);
    expect(terminalFor(ref)).toBeNull();
  } finally {
    connect.mockRestore();
    close.mockRestore();
    unmount();
    disposeTask(ref.task);
    host.remove();
  }
});

it("releases terminals hidden longest ago and rebuilds them from the replay", async () => {
  const task = 14;
  const host = document.body.appendChild(document.createElement("div"));
  host.style.cssText = "width: 600px; height: 300px";
  const outputs = new Map<number, (bytes: Uint8Array) => void>();
  const connect = vi.spyOn(api, "attach").mockImplementation(async (ref, _session, onData) => {
    outputs.set(ref.agent, onData);
    onData(new TextEncoder().encode(`agent ${ref.agent}\r\n`));
  });
  const show = async (agent: number) => {
    const ref = { task, agent };
    const unmount = mount(ref, host);
    await attach(ref, 1);
    await new Promise<void>((resolve) => terminalFor(ref)!.term.write("", resolve));
    return unmount;
  };
  try {
    const first = terminalFor({ task, agent: 0 })!;
    const scrolled = terminalFor({ task, agent: 1 })!;
    (await show(0))();
    let unmount = await show(1);
    scrolled.term.write("\r\n".repeat(100));
    await new Promise<void>((resolve) => scrolled.term.write("", resolve));
    scrolled.term.scrollToTop();
    unmount();
    for (let agent = 2; agent < 7; agent++) (await show(agent))();
    // The oldest is released; the one scrolled back is kept where the user left it.
    expect(terminalFor({ task, agent: 0 })).not.toBe(first);
    expect(terminalFor({ task, agent: 1 })).toBe(scrolled);
    expect(terminalFor({ task, agent: 6 })!.term.buffer.active.getLine(0)?.translateToString(true)).toBe("agent 6");
    unmount = await show(0);
    expect(connect).toHaveBeenCalledTimes(8);
    expect(terminalFor({ task, agent: 0 })!.term.buffer.active.getLine(0)?.translateToString(true)).toBe("agent 0");
    unmount();
    // A released terminal whose agent writes on towards the host's history limit is rebuilt before the limit.
    (await show(7))();
    expect(connect).toHaveBeenCalledTimes(9);
    outputs.get(3)!(new Uint8Array(6 * 1024 * 1024));
    expect(connect).toHaveBeenCalledTimes(10);
    expect(connect.mock.lastCall?.[0]).toEqual({ task, agent: 3 });
  } finally {
    connect.mockRestore();
    disposeTask(task);
    host.remove();
  }
});

it("gives the WebGL context back while the window is hidden", async () => {
  const ref = { task: 15, agent: 0 };
  const host = document.body.appendChild(document.createElement("div"));
  host.style.cssText = "width: 600px; height: 300px";
  const original = Object.getOwnPropertyDescriptor(document, "hidden");
  let hidden = false;
  Object.defineProperty(document, "hidden", { configurable: true, get: () => hidden });
  const visibility = (value: boolean) => {
    hidden = value;
    document.dispatchEvent(new Event("visibilitychange"));
  };
  const unmount = mount(ref, host);
  const entry = terminalFor(ref)!;
  try {
    const webgl = entry.webgl;
    expect(webgl).not.toBeNull();
    visibility(true);
    expect(entry.webgl).toBeNull();
    expect(webgl!.canvases.every((canvas) => canvas.width === 0 && !canvas.isConnected)).toBe(true);
    visibility(false);
    expect(entry.webgl).not.toBeNull();
  } finally {
    if (original) Object.defineProperty(document, "hidden", original);
    else Reflect.deleteProperty(document, "hidden");
    unmount();
    disposeTask(ref.task);
    host.remove();
  }
});

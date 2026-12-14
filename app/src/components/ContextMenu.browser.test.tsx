import { userEvent } from "@vitest/browser/context";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, it, vi } from "vitest";
import { api } from "../lib/api";
import { disposeTask, mount, terminalFor } from "../lib/terminals";
import { ContextMenu } from "./ContextMenu";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

it("consumes Escape while a menu is open over a focused terminal", async () => {
  const host = document.body.appendChild(document.createElement("div"));
  const root = createRoot(host.appendChild(document.createElement("div")));
  const ref = { task: 17, agent: 0 };
  const write = vi.spyOn(api, "write").mockResolvedValue(undefined);
  const unmount = mount(ref, host);
  const { term } = terminalFor(ref)!;
  try {
    term.focus();
    const dismiss = vi.fn(() => root.render(null));
    act(() => root.render(
      <ContextMenu at={{ x: 20, y: 20 }} onDismiss={dismiss} entries={[
        { label: "/one/film.mp4", run: vi.fn() },
        { label: "/two/film.mp4", run: vi.fn() },
      ]} />,
    ));
    expect(document.activeElement).toBe(term.textarea);
    await act(async () => { await userEvent.keyboard("{Escape}"); });
    expect(dismiss).toHaveBeenCalledTimes(1);
    expect(write).not.toHaveBeenCalled();

    await userEvent.keyboard("{Escape}");
    expect(write.mock.calls).toEqual([[ref, "\x1b"]]);
  } finally {
    act(() => root.unmount());
    unmount();
    disposeTask(ref.task);
    host.remove();
    write.mockRestore();
  }
});

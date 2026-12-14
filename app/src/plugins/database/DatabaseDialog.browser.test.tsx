import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, it, vi } from "vitest";
import type { Project } from "../../lib/api";
import type { PanelContext } from "../../ui";
import { Saved } from "./ResultPanel";
import { DatabaseDialog } from "./DatabaseDialog";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

it("only restores complete SQL without omitted parameters to the project editor", async () => {
  const box = document.body.appendChild(document.createElement("div"));
  const root = createRoot(box);
  const command = vi.fn(async (name: string) => {
    if (name === "list") return [[{ id: "local", name: "Test", target: { kind: "sqlite", path: "test.sqlite" } }, null]];
    if (name === "drivers") return [{ kind: "sqlite", name: "SQLite" }];
    if (name === "grants") return [];
    if (name === "run") return { rows: [] };
    if (name === "history")
      return [
        { sql: "SELECT 1", complete: false, parameterized: false },
        { sql: "SELECT ?1", complete: true, parameterized: true },
        { sql: "SELECT 2", complete: true, parameterized: false },
      ];
    throw new Error(name);
  });
  try {
    await act(async () =>
      root.render(
        <DatabaseDialog
          project={{ id: "example" } as Project}
          ctx={{ command } as unknown as PanelContext}
          initialTask={null}
          onDone={() => {}}
        />,
      ),
    );
    await act(async () => document.querySelector<HTMLButtonElement>(".db-tabs button:last-child")!.click());
    const buttons = document.querySelectorAll<HTMLButtonElement>(".db-record");
    expect(Array.from(buttons, (b) => b.disabled)).toEqual([true, true, false]);
    await act(async () => buttons[2].click());
    expect(document.querySelector<HTMLTextAreaElement>(".db-sql-input")!.value).toBe("SELECT 2");
  } finally {
    await act(async () => root.unmount());
    box.remove();
  }
});

it("synchronizes pins in split panes and restores both queries after reopening", async () => {
  const queries = new Set<string>();
  const ctx = {
    call: async () => ({ value: [...queries] }),
    command: async (command: string, args: { saved: boolean; sql: string }) => {
      expect(command).toBe("setSavedQuery");
      if (args.saved) queries.add(args.sql);
      else queries.delete(args.sql);
    },
  } as unknown as PanelContext;
  const connection = { id: "sample", name: "Sample", target: { kind: "sqlite" as const, path: "test.sqlite" } };
  const panes = [document.createElement("div"), document.createElement("div")];
  const roots = panes.map((pane) => createRoot(pane));
  const show = () =>
    act(async () => {
      roots.forEach((pane, i) =>
        pane.render(
          <Saved
            ctx={ctx}
            project="shop"
            connection={connection}
            edit={() => {}}
            report={{
              id: String(i),
              sql: "SELECT " + (i + 1),
              time: 0,
              reusable: true,
              result: { columns: [], rows: [], affected: null, truncated: false, elapsedMs: 1 },
            }}
          />,
        ),
      );
    });
  try {
    await show();
    for (const pane of panes) await act(async () => pane.querySelector<HTMLButtonElement>(".btn")!.click());
    const pins = () => panes.map((pane) => Array.from(pane.querySelectorAll(".db-saved"), (b) => b.textContent?.trim()).sort());
    const both = ["SELECT 1", "SELECT 2"];
    expect(pins()).toEqual([both, both]);
    await act(async () => roots.forEach((pane) => pane.render(null)));
    await show();
    expect(pins()).toEqual([both, both]);
    await act(async () => panes[0].querySelector<HTMLButtonElement>(".btn")!.click());
    expect(pins()).toEqual([["SELECT 2"], ["SELECT 2"]]);
  } finally {
    await act(async () => roots.forEach((pane) => pane.unmount()));
  }
});

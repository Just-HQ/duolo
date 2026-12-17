import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, expect, it, vi } from "vitest";

import "../styles.css";
import type { Automation, AutomationRun, Snapshot, Task } from "../lib/api";
import { AutomationsPage } from "./AutomationsPage";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const DAY = 86_400;
// Nine o'clock this morning, local time: runs group by the local day.
const nine = (() => {
  const d = new Date();
  return new Date(d.getFullYear(), d.getMonth(), d.getDate(), 9).getTime() / 1000;
})();

const result = (status: "ok" | "attention" | "failed" | "waiting", summary: string, at: number) => ({
  status,
  summary,
  at,
  reported: true,
});

const started = (when: number, task: number, status: "ok" | "attention" | "failed", summary: string): AutomationRun => ({
  scheduledFor: when,
  at: when,
  manual: false,
  outcome: "started",
  task,
  code: null,
  params: {},
  result: result(status, summary, when + 420),
  stopped: false,
});

const skipped = (when: number, code: string): AutomationRun => ({
  scheduledFor: when,
  at: when,
  manual: false,
  outcome: "skipped",
  task: null,
  code,
  params: {},
  result: null,
  stopped: false,
});

const automation = (over: Partial<Automation>): Automation => ({
  id: 1,
  name: "Dependency audit",
  project: "shop",
  task: null,
  prompt: "Check dependencies for known vulnerabilities. Don't change anything.",
  agent: null,
  base: null,
  cron: "0 9 * * 1-5",
  account: null,
  enabled: true,
  autoPaused: false,
  nextRunAt: nine + DAY,
  runRequested: false,
  runs: [],
  ...over,
});

const task = (id: number, title: string) => ({ id, title }) as Task;

const snap = {
  projects: [{ id: "shop", name: "shop", root: "/shop", setup: null, tasks: [task(31, "Dependency audit · today"), task(30, "Dependency audit · yesterday")] }],
  automationsProject: "automations",
  botProject: null,
  automations: [
    automation({
      runs: [
        started(nine, 31, "attention", "Two packages have known vulnerabilities.\nBoth have fixed versions."),
        started(nine - DAY, 30, "ok", "Everything is up to date."),
        skipped(nine - 2 * DAY, "missed"),
      ],
    }),
    automation({ id: 2, name: "Nightly tests", cron: "0 2 * * *", runs: [started(nine - DAY, 30, "ok", "All tests pass.")] }),
    automation({ id: 3, name: "Flaky tests", project: "automations", enabled: false, autoPaused: true, nextRunAt: null }),
    automation({ id: 4, name: "TODO cleanup", enabled: false, nextRunAt: null }),
  ],
} as unknown as Snapshot;

let root: Root | undefined;
afterEach(() => {
  act(() => root?.unmount());
  root = undefined;
  document.body.innerHTML = "";
  clearMocks();
});

async function render(onOpenTask = vi.fn(), filter: string | null = null) {
  mockIPC((cmd) => (cmd === "agent_defaults" ? { writer: "author", reviewer: "reader" } : null));
  const r = (root ??= createRoot(document.body.appendChild(document.createElement("div"))));
  await act(async () =>
    r.render(
      <AutomationsPage
        snap={snap}
        filter={filter}
        currentProject={null}
        agents={[]}
        onFilter={vi.fn()}
        onOpenTask={onOpenTask}
        onError={vi.fn()}
      />,
    ),
  );
}

const click = (el: Element | null | undefined) => act(async () => (el as HTMLElement).click());
const text = (selector: string) => [...document.querySelectorAll(selector)].map((e) => e.textContent ?? "");

it("lists each automation's state and filters the ones that want a look", async () => {
  await render();
  expect(text(".automation-row .automation-name")).toEqual(["Flaky tests", "Dependency audit", "Nightly tests", "TODO cleanup"]);
  // Oldest run on the left, newest on the right.
  const dots = [...document.querySelectorAll(".automation-row")[1].querySelectorAll(".automation-dot")];
  expect(dots.map((d) => d.className.replace("automation-dot ", ""))).toEqual(["is-skipped", "is-ok", "is-attention"]);
  expect(document.querySelector(".automation-row .automation-next")?.textContent).toBe("Paused after 3 failures in a row");

  await click([...document.querySelectorAll(".automation-seg")].find((b) => b.textContent?.startsWith("Needs a look")));
  expect(text(".automation-row .automation-name")).toEqual(["Flaky tests", "Dependency audit"]);
  await click([...document.querySelectorAll(".automation-seg")].find((b) => b.textContent?.startsWith("Paused")));
  expect(text(".automation-row .automation-name")).toEqual(["Flaky tests", "TODO cleanup"]);
});

it("opens an automation's runs by day, the latest result open, skipped ones on request", async () => {
  const onOpenTask = vi.fn();
  await render(onOpenTask);
  await click(document.querySelectorAll(".automation-row")[1]);
  expect(document.querySelector(".automations-head h1")?.textContent).toBe("Dependency audit");
  expect(text(".automation-day h3").slice(0, 2)).toEqual(["Today", "Yesterday"]);
  expect(document.querySelector(".automation-history-head .dim")?.textContent).toBe(
    "Last 3: 1 all good · 1 needs a look · 1 skipped",
  );
  expect(document.querySelectorAll(".automation-bar")).toHaveLength(3);
  // The latest result reads in full; its task opens from there.
  expect(document.querySelector(".automation-run.is-open .automation-run-summary")?.textContent).toContain("Both have fixed versions.");
  await click(document.querySelector(".automation-run.is-open .automation-run-foot .btn"));
  expect(onOpenTask).toHaveBeenCalledWith(31);

  expect(document.querySelectorAll(".automation-run")).toHaveLength(3);
  await click(document.querySelector(".automation-skip-toggle input"));
  expect(document.querySelectorAll(".automation-run")).toHaveLength(2);

  await click(document.querySelector(".automations-head .icon-btn"));
  expect(document.querySelectorAll(".automation-row")).toHaveLength(4);
});

it("leaves an automation's page for the list when another project is picked from the sidebar", async () => {
  await render();
  await click(document.querySelectorAll(".automation-row")[1]);
  expect(document.querySelector(".automations-head h1")?.textContent).toBe("Dependency audit");
  await render(vi.fn(), "automations");
  expect(text(".automation-row .automation-name")).toEqual(["Flaky tests"]);
});

it("keeps the name and the switch in view in a narrow window", async () => {
  await render();
  const table = document.querySelector<HTMLElement>(".automation-table")!;
  (document.body.firstElementChild as HTMLElement).style.width = "456px";
  const row = document.querySelector(".automation-row")!;
  expect(row.querySelector(".automation-name")!.getBoundingClientRect().width).toBeGreaterThan(100);
  expect(row.querySelector(".switch")!.getBoundingClientRect().right).toBeLessThanOrEqual(table.getBoundingClientRect().right);
});

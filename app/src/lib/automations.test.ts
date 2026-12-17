import { describe, expect, it } from "vitest";

import type { Automation, AutomationRun } from "./api";
import { automationKind, needsLook, runCounts, runDuration, runKind, runsByDay } from "./automations";

const run = (over: Partial<AutomationRun> = {}): AutomationRun => ({
  scheduledFor: 1_000,
  at: 1_000,
  manual: false,
  outcome: "started",
  task: 1,
  code: null,
  params: {},
  result: null,
  stopped: false,
  ...over,
});

const result = (status: "ok" | "attention" | "failed" | "waiting", at = 1_420) => ({ status, summary: "", at, reported: true });

const automation = (over: Partial<Automation> = {}): Automation => ({
  id: 1,
  name: "Audit",
  project: "shop",
  task: null,
  prompt: "Check dependencies",
  agent: null,
  base: null,
  cron: "0 9 * * 1-5",
  account: null,
  enabled: true,
  autoPaused: false,
  nextRunAt: null,
  runRequested: false,
  runs: [],
  ...over,
});

describe("runKind", () => {
  it("reads the reported result, and waiting as wanting a look", () => {
    expect(runKind(run({ result: result("ok") }))).toBe("ok");
    expect(runKind(run({ result: result("attention") }))).toBe("attention");
    expect(runKind(run({ result: result("waiting") }))).toBe("attention");
    expect(runKind(run({ result: result("failed") }))).toBe("failed");
  });

  it("tells a run without a result from one that never started", () => {
    expect(runKind(run())).toBe("running");
    expect(runKind(run({ stopped: true }))).toBe("stopped");
    expect(runKind(run({ outcome: "starting", task: null }))).toBe("running");
    expect(runKind(run({ outcome: "skipped", task: null, code: "busy" }))).toBe("skipped");
    expect(runKind(run({ outcome: "failed", task: null, code: "internal" }))).toBe("failed");
  });
});

describe("needsLook", () => {
  it("looks at the latest run that ran and at an automatic pause", () => {
    expect(needsLook(automation())).toBe(false);
    const skipped = run({ outcome: "skipped", task: null, code: "busy" });
    expect(needsLook(automation({ runs: [skipped, run({ result: result("waiting") })] }))).toBe(true);
    expect(needsLook(automation({ runs: [run({ result: result("attention") }), run({ result: result("ok") })] }))).toBe(true);
    expect(needsLook(automation({ runs: [run({ result: result("ok") }), run({ result: result("failed") })] }))).toBe(false);
    expect(needsLook(automation({ enabled: false, autoPaused: true }))).toBe(true);
  });
});

describe("automationKind", () => {
  it("shows a pause, else the latest run that ran", () => {
    expect(automationKind(automation({ enabled: false }))).toBe("paused");
    expect(automationKind(automation({ enabled: false, autoPaused: true }))).toBe("failed");
    expect(automationKind(automation())).toBe("idle");
    const skipped = run({ outcome: "skipped", task: null, code: "missed" });
    expect(automationKind(automation({ runs: [skipped, run({ result: result("ok") })] }))).toBe("ok");
  });
});

describe("runsByDay", () => {
  it("groups runs by the local day they ran on, manual ones by when they were started", () => {
    const nine = new Date(2026, 11, 16, 9, 0).getTime() / 1000;
    const day = new Date(2026, 11, 16).getTime() / 1000;
    const before = new Date(2026, 11, 15).getTime() / 1000;
    const runs = [
      run({ manual: true, scheduledFor: 0, at: nine + 3_600 }),
      run({ scheduledFor: nine, at: nine + 2 }),
      run({ scheduledFor: nine - 86_400, at: nine - 86_400 }),
    ];
    const days = runsByDay(runs);
    expect(days.map((d) => d.day)).toEqual([day, before]);
    expect(days[0].runs).toHaveLength(2);
  });

  it("keeps a late run with its own day when it sits among another day's runs", () => {
    const late = new Date(2026, 11, 15, 23, 0).getTime() / 1000;
    const early = new Date(2026, 11, 16, 0, 30).getTime() / 1000;
    const runs = [
      run({ scheduledFor: late, at: early + 7 * 3_600 }),
      run({ manual: true, scheduledFor: 0, at: early }),
      run({ scheduledFor: late - 3_600, at: late - 3_600 }),
    ];
    const days = runsByDay(runs);
    expect(days.map((d) => d.runs.length)).toEqual([1, 2]);
    expect(days[0].day).toBe(new Date(2026, 11, 16).getTime() / 1000);
  });

  it("orders a day's runs by when they ran, not when they started", () => {
    const nine = new Date(2026, 11, 16, 9, 0).getTime() / 1000;
    const late = run({ scheduledFor: nine, at: nine + 2 * 3_600 });
    const manual = run({ manual: true, scheduledFor: 0, at: nine + 3_600 });
    expect(runsByDay([late, manual])[0].runs).toEqual([manual, late]);
  });
});

describe("runCounts and runDuration", () => {
  it("counts each kind and measures a run to its result", () => {
    const runs = [run({ result: result("ok") }), run({ result: result("ok") }), run({ outcome: "skipped", task: null })];
    expect(runCounts(runs)).toEqual({ ok: 2, attention: 0, failed: 0, running: 0, stopped: 0, skipped: 1 });
    expect(runDuration(run({ result: result("ok", 1_420) }))).toBe(420);
    expect(runDuration(run())).toBeNull();
  });
});

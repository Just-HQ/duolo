// How a scheduled task's runs read on the page: one kind per run (its color and icon), whether the automation wants a
// look, and the history grouped by day. The phone apps read the overview's run statuses the same way.

import type { Automation, AutomationRun } from "./api";

/** What a run came to: the result the agent reported, still running, stopped (its task closed before a result),
 * skipped, or not started at all (`failed`). */
export type RunKind = "ok" | "attention" | "failed" | "running" | "stopped" | "skipped";

export function runKind(run: AutomationRun): RunKind {
  if (run.outcome === "skipped") return "skipped";
  if (run.outcome === "failed") return "failed";
  switch (run.result?.status) {
    case "ok":
      return "ok";
    case "attention":
    case "waiting":
      return "attention";
    case "failed":
      return "failed";
    default:
      return run.stopped ? "stopped" : "running";
  }
}

/** When it ran (Unix seconds): a run started by hand at that moment, a scheduled one at its time. */
export const runTime = (run: AutomationRun) => (run.manual ? run.at : run.scheduledFor);

/** Its latest run that did run (not skipped). */
export const latestRun = (a: Automation): AutomationRun | undefined => a.runs.find((r) => runKind(r) !== "skipped");

/** Wants a look: paused after failing, or its latest run that did run found something, failed or waits for you (a
 * later skip, say while that run's task is still busy, doesn't hide it). */
export function needsLook(a: Automation): boolean {
  const latest = latestRun(a);
  const kind = latest ? runKind(latest) : null;
  return a.autoPaused || kind === "attention" || kind === "failed";
}

/** The automation's own state, for its icon: paused, else what its latest run came to. */
export function automationKind(a: Automation): RunKind | "paused" | "idle" {
  if (!a.enabled) return a.autoPaused ? "failed" : "paused";
  const latest = latestRun(a);
  return latest ? runKind(latest) : "idle";
}

/** How many runs came to each kind. */
export function runCounts(runs: AutomationRun[]): Record<RunKind, number> {
  const counts: Record<RunKind, number> = { ok: 0, attention: 0, failed: 0, running: 0, stopped: 0, skipped: 0 };
  for (const r of runs) counts[runKind(r)] += 1;
  return counts;
}

/** Runs grouped by the local day they ran on, newest day first, each day's newest first, all by when they ran
 * (`runTime`): a late run (started after its time) still goes to its own day and place. */
export function runsByDay(runs: AutomationRun[]): { day: number; runs: AutomationRun[] }[] {
  const days = new Map<number, AutomationRun[]>();
  for (const run of [...runs].sort((a, b) => runTime(b) - runTime(a))) {
    const d = new Date(runTime(run) * 1000);
    const day = new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime() / 1000;
    const list = days.get(day);
    if (list) list.push(run);
    else days.set(day, [run]);
  }
  return [...days].map(([day, runs]) => ({ day, runs })).sort((a, b) => b.day - a.day);
}

/** How long a run took (seconds): from its start to its result; null until it has one. */
export function runDuration(run: AutomationRun): number | null {
  return run.result && run.outcome === "started" ? Math.max(0, run.result.at - run.at) : null;
}

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, expect, it, vi } from "vitest";

import "../styles.css";
import type { TokenReport } from "../lib/api";
import { TokenPage } from "./TokenPage";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const tokens = (input: number, cacheRead: number, cacheWrite: number, output: number) => ({ input, cacheRead, cacheWrite, output });
const day = 86_400;

function report(days: number): TokenReport {
  return {
    at: 0,
    days,
    hourly: days === 1,
    total: tokens(300, 9000, 500, 200),
    sessions: 12,
    agents: [
      { agent: "author", name: "Author", color: "var(--orange)", tokens: tokens(200, 7000, 400, 150), sessions: 9 },
      { agent: "reader", name: "Reader", tokens: tokens(100, 2000, 100, 50), sessions: 3 },
    ],
    models: [
      { model: "author-large", agent: "author", tokens: tokens(200, 7000, 400, 150) },
      { model: "reader-1", agent: "reader", tokens: tokens(100, 2000, 100, 50) },
    ],
    buckets: Array.from({ length: days === 1 ? 24 : days }, (_, i) => ({
      start: 1_797_000_000 + i * (days === 1 ? 3600 : day),
      agents: [i % 3 === 0 ? 0 : 1000 + i * 50, i % 2 ? 300 : 0],
    })),
  };
}

let root: Root;
afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = "";
  clearMocks();
  localStorage.clear();
});

it("shows the period asked for and asks again for another", async () => {
  const asked: number[] = [];
  mockIPC((cmd, args) => {
    if (cmd !== "token_usage") return null;
    const days = (args as { days: number }).days;
    asked.push(days);
    return report(days);
  });
  root = createRoot(document.body.appendChild(document.createElement("div")));
  await act(async () => root.render(<TokenPage onError={vi.fn()} />));
  expect(asked).toEqual([7]);
  expect(document.querySelectorAll(".token-col")).toHaveLength(7);
  // Two agents, both in the legend and the list; the one without a color of its own gets one of the series.
  expect(document.querySelectorAll(".token-legend")).toHaveLength(2);
  const rows = document.querySelectorAll(".token-section .token-row");
  expect(rows).toHaveLength(4);
  expect(rows[0].textContent).toContain("Author");
  expect(rows[0].textContent).toContain("78%");
  // The tallest day fills the chart, and an empty day has no bar to speak of.
  const heights = [...document.querySelectorAll<HTMLElement>(".token-stack")].map((s) => s.getBoundingClientRect().height);
  expect(Math.max(...heights)).toBeGreaterThan(100);
  expect(heights[0]).toBeLessThanOrEqual(1);

  const tabs = document.querySelectorAll<HTMLButtonElement>(".token-periods button");
  await act(async () => tabs[0].click());
  expect(asked[asked.length - 1]).toBe(1);
  expect(document.querySelectorAll(".token-col")).toHaveLength(24);
  expect(localStorage.getItem("duolo.tokenPeriod")).toBe("1");
});

it("says when nothing was used", async () => {
  mockIPC((cmd) => (cmd === "token_usage" ? { ...report(7), total: tokens(0, 0, 0, 0), agents: [], models: [] } : null));
  root = createRoot(document.body.appendChild(document.createElement("div")));
  await act(async () => root.render(<TokenPage onError={vi.fn()} />));
  expect(document.querySelector(".token-summary")).toBeNull();
  expect(document.querySelector(".automations-empty")).not.toBeNull();
});

it("drops a refresh's answer once another period is picked", async () => {
  const waiting: ((r: TokenReport) => void)[] = [];
  mockIPC((cmd, args) => {
    if (cmd !== "token_usage") return null;
    const days = (args as { days: number }).days;
    return new Promise<TokenReport>((answer) => waiting.push(() => answer(report(days))));
  });
  root = createRoot(document.body.appendChild(document.createElement("div")));
  await act(async () => root.render(<TokenPage onError={vi.fn()} />));
  await act(async () => waiting.shift()!(report(7)));
  // Refreshed (7 days), then 30 days picked before the refresh is answered.
  await act(async () => document.querySelector<HTMLButtonElement>(".token-page .icon-btn")!.click());
  await act(async () => document.querySelectorAll<HTMLButtonElement>(".token-periods button")[2].click());
  const [refresh, thirty] = waiting.splice(0);
  await act(async () => thirty(report(30)));
  await act(async () => refresh(report(7)));
  expect(document.querySelectorAll(".token-col")).toHaveLength(30);
  expect(document.querySelector(".token-page .icon-btn")!.hasAttribute("disabled")).toBe(false);
});

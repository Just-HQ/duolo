import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, expect, it, vi } from "vitest";

import { api, type AccountUsage } from "../lib/api";
import { loadPlugins } from "../lib/plugins";
import { AccountSettings } from "./AccountSettings";


(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let root: Root;

afterEach(async () => {
  await act(async () => root.unmount());
  document.body.innerHTML = "";
  clearMocks();
  vi.restoreAllMocks();
});

it.each([
  [null, "signedOut", null, 1, false],
  [null, null, null, 1, false],
  [null, null, 20, 1, false],
  [null, null, 100, 0, false],
  [false, null, 20, 0, true],
  [true, "signedOut", null, 1, false],
  [true, null, 100, 0, false],
] as const)("login %s, usage error %s, usage %s%%", async (signedIn, problem, percent, available, signIn) => {
  mockIPC(() => undefined, { shouldMockEvents: true });
  // Loaded as the app does: a module mock is unreliable in browser mode once many files share the run.
  vi.spyOn(api, "agentPlugins").mockResolvedValue([
    { id: "toy", name: "Toy", accounts: true } as Awaited<ReturnType<typeof api.agentPlugins>>[number],
  ]);
  await loadPlugins();
  vi.spyOn(api, "autoSwitchAccount").mockResolvedValue(false);
  vi.spyOn(api, "freshSessionOnSwitch").mockResolvedValue(false);
  vi.spyOn(api, "agentAccounts").mockResolvedValue([{ id: "", source: "default", email: "", signedIn, chosen: true }]);
  const row: AccountUsage = {
    agent: "toy", account: "", source: "default", email: "", plan: null, renewsAt: null,
    windows: percent === null ? [] : [{ minutes: 300, model: null, percent, resetsAt: null, level: "normal", runsOutAt: null }],
    extra: null, resetCredits: null, checkedAt: percent === null ? null : 1, problem,
  };
  vi.spyOn(api, "agentUsage").mockResolvedValue([row]);
  root = createRoot(document.body.appendChild(document.createElement("div")));
  await act(async () => root.render(<AccountSettings onError={vi.fn()} />));
  expect(document.querySelector(".account-head .meta")?.textContent).toBe(`Accounts: 1 · available: ${available}`);
  expect(document.querySelector(".account-row.is-chosen")).not.toBeNull();
  expect(!!document.querySelector(".account-signed-out button")).toBe(signIn);
});

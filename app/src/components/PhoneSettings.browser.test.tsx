import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";

import "../styles.css";
import { api } from "../lib/api";
import { PhoneSettings } from "./PhoneSettings";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root | null = null;

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  document.body.innerHTML = "";
  vi.restoreAllMocks();
});

function mockPhoneSettings() {
  vi.spyOn(api, "linkStatus").mockResolvedValue({ state: "online" });
  vi.spyOn(api, "linkPhones").mockResolvedValue([
    { id: "phone-1", name: "iPhone", platform: "ios", online: false, pairedAt: 1_700_000_000_000, lastSeen: 1_700_000_100_000 },
  ]);
  vi.spyOn(api, "linkInstallCode").mockResolvedValue({ url: "https://example.com/app", svg: "<svg/>" });
  vi.spyOn(api, "linkHidePreviews").mockResolvedValue(false);
  vi.spyOn(api, "linkLocalhost").mockResolvedValue(true);
  vi.spyOn(api, "linkTerminal").mockResolvedValue(true);
  vi.spyOn(api, "offlineSummary").mockResolvedValue({ sleep: 2, update: 0, quit: 3, crash: 0 });
  vi.spyOn(api, "backgroundSettings").mockResolvedValue({ launchAtLogin: false, loginAsked: false, keepAwake: true });
  vi.spyOn(api, "appInfo").mockResolvedValue({ version: "0.0.0", dataDir: "/tmp", configFile: "/tmp/config.json" });
}

describe("PhoneSettings", () => {
  it("scrolls its cards in a short dialog instead of squeezing the toggle rows together", async () => {
    mockPhoneSettings();
    const host = document.body.appendChild(document.createElement("div"));
    host.innerHTML =
      '<div class="dialog settings-dialog"><section class="settings-body">' +
      '<header class="settings-body-head"><div class="grow"><h2>Phone</h2></div></header>' +
      '<div class="settings-pane"></div></section></div>';
    const pane = host.querySelector<HTMLElement>(".settings-pane")!;
    root = createRoot(pane);
    await act(async () => root!.render(<PhoneSettings onError={(err) => { throw err; }} />));
    await vi.waitFor(() => {
      expect(pane.querySelector(".install-qr")).not.toBeNull();
      expect(pane.querySelectorAll("input.switch:not(:disabled)")).toHaveLength(3);
      expect(pane.textContent).toContain("iPhone");
    });

    // The dialog is 620px tall; the cards keep their content height and the pane scrolls.
    expect(pane.scrollHeight).toBeGreaterThan(pane.clientHeight);
    expect(["auto", "scroll"], "the pane lets the user scroll to the cards below").toContain(
      getComputedStyle(pane).overflowY,
    );
    const rows = [...pane.querySelectorAll<HTMLElement>(".settings-card.settings-row")];
    expect(rows).toHaveLength(3);
    for (const row of rows) {
      expect(row.getBoundingClientRect().height).toBeGreaterThanOrEqual(row.scrollHeight);
    }
  });
});

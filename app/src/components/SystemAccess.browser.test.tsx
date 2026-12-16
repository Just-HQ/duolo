import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, it, vi } from "vitest";
import { api, type NotificationSettings } from "../lib/api";
import { Notifications } from "./SettingsDialog";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

vi.mock("../lib/platform", async (original) => ({ ...await original<typeof import("../lib/platform")>(), isMac: true }));

it("rechecks the requested path on return without overwriting newer preferences", async () => {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  const initial: NotificationSettings = {permission: "granted", microphone: "granted", accessibility: "granted", needsYou: true, done: true};
  const read = vi.spyOn(api, "notificationSettings").mockResolvedValue(initial);
  const save = vi.spyOn(api, "setNotificationSettings").mockResolvedValue(undefined);
  const settings = vi.spyOn(api, "openSystemSettings").mockResolvedValue(undefined);
  const check = vi.spyOn(api, "pathReadable").mockResolvedValue(true);
  try {
    await act(async () => root.render(<Notifications onError={vi.fn()} accessPath="/project" />));
    expect(check).not.toHaveBeenCalled();
    const disk = div.querySelector<HTMLButtonElement>('button[aria-describedby="access-disk"]')!;
    await act(async () => disk.click());
    expect(settings).toHaveBeenCalledWith("disk");
    let stale!: () => void;
    read.mockImplementationOnce(() => new Promise((resolve) => { stale = () => resolve(initial); }));
    await act(async () => { window.dispatchEvent(new Event("focus")); });
    expect(check).toHaveBeenCalledWith("/project");
    expect(div.querySelector('[role="status"]')?.textContent).toContain("/project");
    const [needsYou, done] = div.querySelectorAll<HTMLInputElement>("input");
    act(() => needsYou.click());
    await act(async () => stale());
    expect(needsYou.checked).toBe(false);
    act(() => done.click());
    expect(save).toHaveBeenLastCalledWith({needsYou: false, done: false});
  } finally {
    act(() => root.unmount());
    div.remove();
    vi.restoreAllMocks();
  }
});

it("reports unavailable notification and microphone settings through the app error handler", async () => {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  const onError = vi.fn();
  const unavailable = { code: "systemSettingsUnavailable" };
  vi.spyOn(api, "notificationSettings").mockResolvedValue({
    permission: "unknown", microphone: "unknown", accessibility: "unknown", needsYou: true, done: true,
  });
  const settings = vi.spyOn(api, "openSystemSettings").mockRejectedValue(unavailable);
  try {
    await act(async () => root.render(<Notifications onError={onError} />));
    for (const pane of ["notifications", "microphone"]) {
      const button = div.querySelector<HTMLButtonElement>(`button[aria-describedby="access-${pane}"]`)!;
      await act(async () => button.click());
      expect(settings).toHaveBeenLastCalledWith(pane);
      expect(onError).toHaveBeenCalledWith(unavailable);
      expect(button.disabled).toBe(false);
      onError.mockClear();
    }
  } finally {
    act(() => root.unmount());
    div.remove();
    vi.restoreAllMocks();
  }
});

it("asks the system for accessibility once, then leads to System Settings", async () => {
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  const initial: NotificationSettings = {permission: "granted", microphone: "granted", accessibility: "notDetermined", needsYou: true, done: true};
  const read = vi.spyOn(api, "notificationSettings").mockResolvedValue(initial);
  const request = vi.spyOn(api, "requestSystemPermission").mockResolvedValue("denied");
  const settings = vi.spyOn(api, "openSystemSettings").mockResolvedValue(undefined);
  try {
    await act(async () => root.render(<Notifications onError={vi.fn()} />));
    const button = () => div.querySelector<HTMLButtonElement>('button[aria-describedby="access-accessibility"]')!;
    read.mockResolvedValue({ ...initial, accessibility: "denied" });
    await act(async () => button().click());
    expect(request).toHaveBeenCalledWith("accessibility");
    expect(div.querySelector("#access-accessibility .access-off")).not.toBeNull();
    await act(async () => button().click());
    expect(settings).toHaveBeenCalledWith("accessibility");
    expect(request).toHaveBeenCalledTimes(1);
  } finally {
    act(() => root.unmount());
    div.remove();
    vi.restoreAllMocks();
  }
});

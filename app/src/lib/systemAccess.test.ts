import { describe, expect, it } from "vitest";
import { accessPanes, enqueueAccess, hasSeenAccess, markAccessSeen, needsNotificationReminder, permissionAction, receivedFirstPrompt } from "./systemAccess";

describe("system permissions", () => {
  it("queues overlapping prompts and coalesces repeated requests", () => {
    const folder = { folderError: "Denied", path: "/project" };
    const queue = enqueueAccess(enqueueAccess(["intro"], folder), "microphone");
    expect(enqueueAccess(queue, { ...folder })).toBe(queue);
    expect(enqueueAccess(queue, "microphone")).toBe(queue);
    expect(enqueueAccess(queue, "notifications")).toEqual(["intro", folder, "microphone", "notifications"]);
  });
  it("remembers onboarding independently of the later notification reminder", () => {
    expect(hasSeenAccess("intro")).toBe(false);
    markAccessSeen("intro");
    expect(hasSeenAccess("intro")).toBe(true);
    expect(hasSeenAccess("notifications")).toBe(false);
  });
  it("leads with full disk access and ends with accessibility only on macOS", () => {
    expect(accessPanes(true, "intro")).toEqual(["disk", "files", "notifications", "microphone", "accessibility"]);
    expect(accessPanes(false, "intro")).toEqual(["notifications", "microphone"]);
    expect(accessPanes(true, { folderError: "Denied" })).toEqual(["disk", "files"]);
    expect(accessPanes(true, "microphone")).toEqual(["microphone"]);
  });
  it("requests only undecided permissions and lets the OS manage the rest", () => {
    expect(permissionAction("notDetermined")).toBe("request");
    for (const state of ["denied", "granted", "unknown", undefined] as const) {
      expect(permissionAction(state)).toBe("settings");
    }
  });
  it("waits for a blank task to receive a prompt and ignores restored and switched tasks", () => {
    const task = { id: 6, prompt: "Run the tests" };
    expect(receivedFirstPrompt(null, task)).toBe(false);
    expect(receivedFirstPrompt(6, { ...task, prompt: "" })).toBe(false);
    expect(receivedFirstPrompt(6, task)).toBe(true);
    expect(receivedFirstPrompt(5, task)).toBe(false);
    expect(receivedFirstPrompt(6, undefined)).toBe(false);
  });
  it("respects disabled task alerts and unknown OS status", () => {
    const prefs = { done: false, needsYou: true, microphone: "unknown", accessibility: "unknown", permission: "denied" } as const;
    expect(needsNotificationReminder(prefs)).toBe(true);
    expect(needsNotificationReminder({ ...prefs, permission: "notDetermined" })).toBe(true);
    expect(needsNotificationReminder({ ...prefs, needsYou: false })).toBe(false);
    expect(needsNotificationReminder({ ...prefs, permission: "granted" })).toBe(false);
    expect(needsNotificationReminder({ ...prefs, permission: "unknown" })).toBe(false);
  });
});

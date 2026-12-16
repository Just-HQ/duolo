import type { NotificationSettings, SettingsPane, Task } from "./api";

export type AccessPane = Exclude<SettingsPane, "speech" | "sound">;
export type AccessPrompt = "intro" | "notifications" | "microphone" | { folderError: string; path?: string };

/** Keep the current dialog in place. Repeated errors for the same path need only one reminder. */
export function enqueueAccess(queue: AccessPrompt[], next: AccessPrompt) {
  const same = (item: AccessPrompt) => item === next || (typeof item === "object" && typeof next === "object"
    && (item.path ?? item.folderError) === (next.path ?? next.folderError));
  return queue.some(same) ? queue : [...queue, next];
}

export function permissionAction(status?: NotificationSettings["permission"]) {
  return status === "notDetermined" ? "request" : "settings";
}

/** A project can open on an empty task. Wait until its first message, in chat or the terminal. */
export function receivedFirstPrompt(blank: number | null, task?: Pick<Task, "id" | "prompt">) {
  return task?.id === blank && !!task.prompt;
}

export function needsNotificationReminder(settings: NotificationSettings) {
  return (settings.done || settings.needsYou) && (settings.permission === "denied" || settings.permission === "notDetermined");
}

export function accessPanes(mac: boolean, prompt: AccessPrompt): AccessPane[] {
  if (prompt === "microphone" || prompt === "notifications") return [prompt];
  const files: AccessPane[] = mac ? ["disk", "files"] : [];
  const control: AccessPane[] = mac ? ["accessibility"] : [];
  return prompt === "intro" ? [...files, "notifications", "microphone", ...control] : files;
}

// Keep the guide usable even if the webview cannot persist preferences.
const seen = new Set<string>();
export function hasSeenAccess(kind: "intro" | "notifications") {
  if (seen.has(kind)) return true;
  try {
    return localStorage.getItem("duolo.systemAccess." + kind) === "1";
  } catch {
    return false;
  }
}

export function markAccessSeen(kind: "intro" | "notifications") {
  seen.add(kind);
  try {
    localStorage.setItem("duolo.systemAccess." + kind, "1");
  } catch {
    // The in-memory flag still suppresses repeats for this session.
  }
}

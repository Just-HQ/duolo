// The request being written in the new-task panel, one per project, kept while the panel is closed (Esc, a click
// outside, a restart) and while the task is being created, so it comes back if creating fails. The text and the issue
// it was filled from: the rest of the panel has defaults. Kept on this computer (a per-viewer convenience).
import type { IssueDraft } from "./api";

export interface NewTaskDraft {
  text: string;
  /** The issue the text was filled from: its repo, and the text it filled in (later typing is the user's own). */
  issue?: { repo: string; draft: IssueDraft; filled: string } | null;
}

const KEY = "duolo.newTaskDrafts";
const listeners = new Set<(project: string, draft: NewTaskDraft) => void>();

function readAll(): Record<string, NewTaskDraft> {
  try {
    const all = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    return all && typeof all === "object" ? all : {};
  } catch {
    // Storage unavailable or unreadable: no drafts.
    return {};
  }
}

export function readNewTaskDraft(project: string): NewTaskDraft | null {
  const draft = readAll()[project];
  return typeof draft?.text === "string" && draft.text.trim() ? draft : null;
}

/** Keeps `draft` as `project`'s; a blank one (or null) is no draft. */
export function saveNewTaskDraft(project: string, draft: NewTaskDraft | null) {
  const all = readAll();
  if (draft?.text.trim()) all[project] = draft;
  else delete all[project];
  try {
    localStorage.setItem(KEY, JSON.stringify(all));
  } catch {
    // Not kept this time; the panel still works.
  }
}

/**
 * Takes `project`'s draft away while the task is created from it; the returned function puts it back when that
 * failed, unless a newer one was written in the meantime, and hands it to a panel opened meanwhile.
 */
export function takeNewTaskDraft(project: string, draft: NewTaskDraft): () => void {
  saveNewTaskDraft(project, null);
  return () => {
    if (readNewTaskDraft(project)) return;
    saveNewTaskDraft(project, draft);
    for (const listener of listeners) listener(project, draft);
  };
}

/** Calls `listener` when a draft comes back from a failed create; returns the unsubscribe. */
export function onNewTaskDraftBack(listener: (project: string, draft: NewTaskDraft) => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

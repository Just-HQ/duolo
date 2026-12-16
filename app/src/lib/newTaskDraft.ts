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
const listeners = new Set<(key: string, draft: NewTaskDraft) => void>();

/**
 * Whose draft it is: a project's id is its folder's name (with its host's), free again once it's removed, so its
 * folder too.
 */
export function newTaskDraftKey(project: { id: string; root: string }): string {
  return `${project.id}\n${project.root}`;
}

function readAll(): Map<string, unknown> {
  try {
    const all = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    // A map: a key like `__proto__` is a key like any other.
    return new Map(all && typeof all === "object" ? Object.entries(all) : []);
  } catch {
    // Storage unavailable or unreadable: no drafts.
    return new Map();
  }
}

/** What was kept for `key`, as far as it still reads: an issue that doesn't is left off, the text kept. */
export function readNewTaskDraft(key: string): NewTaskDraft | null {
  const draft = readAll().get(key) as Partial<NewTaskDraft> | undefined;
  if (typeof draft?.text !== "string" || !draft.text.trim()) return null;
  const issue = draft.issue;
  const ref = issue?.draft?.issue;
  const linked =
    typeof issue?.repo === "string" &&
    typeof issue.filled === "string" &&
    typeof issue.draft?.prompt === "string" &&
    typeof ref?.number === "number" &&
    typeof ref.url === "string" &&
    typeof ref.title === "string";
  return { text: draft.text, issue: linked ? issue : null };
}

/** Keeps `draft` as `key`'s; a blank one (or null) is no draft. */
export function saveNewTaskDraft(key: string, draft: NewTaskDraft | null) {
  const all = readAll();
  if (draft?.text.trim()) all.set(key, draft);
  else all.delete(key);
  try {
    localStorage.setItem(KEY, JSON.stringify(Object.fromEntries(all)));
  } catch {
    // Not kept this time; the panel still works.
  }
}

/**
 * Takes `key`'s draft away while the task is created from it; the returned function puts it back when that failed,
 * unless a newer one was written in the meantime, and hands it to a panel opened meanwhile.
 */
export function takeNewTaskDraft(key: string, draft: NewTaskDraft): () => void {
  saveNewTaskDraft(key, null);
  return () => {
    if (readNewTaskDraft(key)) return;
    saveNewTaskDraft(key, draft);
    for (const listener of listeners) listener(key, draft);
  };
}

/** Calls `listener` when a draft comes back from a failed create; returns the unsubscribe. */
export function onNewTaskDraftBack(listener: (key: string, draft: NewTaskDraft) => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

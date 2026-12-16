// The request being written in the new-task panel, kept while the panel is closed (Esc, a click outside, a restart)
// and while the task is being created, so it comes back if creating fails. One draft, for the project it was written
// for: the text and the issue it was filled from (the rest of the panel has defaults). Kept on this computer (a
// per-viewer convenience).
import type { IssueDraft } from "./api";

export interface NewTaskDraft {
  /** The project it's for (`newTaskDraftKey`). */
  project: string;
  text: string;
  /** The issue the text was filled from: its repo, and the text it filled in (later typing is the user's own). */
  issue?: { repo: string; draft: IssueDraft; filled: string } | null;
}

const KEY = "duolo.newTaskDraft";

/**
 * Which project a draft is for: a project's id is its folder's name (with its host's), free again once it's removed,
 * so its folder too.
 */
export function newTaskDraftKey(project: { id: string; root: string }): string {
  return `${project.id}\n${project.root}`;
}

/** The draft, as far as it still reads: an issue that doesn't is left off, the text kept. */
export function readNewTaskDraft(): NewTaskDraft | null {
  let draft: Partial<NewTaskDraft> | null;
  try {
    draft = JSON.parse(localStorage.getItem(KEY) ?? "null");
  } catch {
    // Storage unavailable or unreadable: no draft.
    return null;
  }
  if (typeof draft?.project !== "string" || typeof draft.text !== "string" || !draft.text.trim()) return null;
  const issue = draft.issue;
  const ref = issue?.draft?.issue;
  const linked =
    typeof issue?.repo === "string" &&
    typeof issue.filled === "string" &&
    typeof issue.draft?.prompt === "string" &&
    typeof issue.draft.branchLabel === "string" &&
    typeof ref?.number === "number" &&
    typeof ref.url === "string" &&
    typeof ref.title === "string";
  return { project: draft.project, text: draft.text, issue: linked ? issue : null };
}

/** Keeps `draft`; a blank one (or null) is no draft. */
export function saveNewTaskDraft(draft: NewTaskDraft | null) {
  try {
    if (draft?.text.trim()) localStorage.setItem(KEY, JSON.stringify(draft));
    else localStorage.removeItem(KEY);
  } catch {
    // Not kept this time; the panel still works.
  }
}

/**
 * Takes the draft away while the task is created from it; the returned function puts it back when that failed,
 * unless another one was written in the meantime.
 */
export function takeNewTaskDraft(draft: NewTaskDraft): () => void {
  saveNewTaskDraft(null);
  return () => {
    if (!readNewTaskDraft()) saveNewTaskDraft(draft);
  };
}

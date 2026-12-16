// The request being written in the new-task panel, kept while the panel is closed (Esc, a click outside, another
// window or a restart) and while the task is being created, so it comes back if creating fails. Only the text: it's
// what took the work, and the rest of the panel has defaults. Kept on this computer (a per-viewer convenience).

const KEY = "duolo.newTaskDraft";

export function readNewTaskDraft(): string {
  try {
    return localStorage.getItem(KEY) ?? "";
  } catch {
    // Storage unavailable: start empty.
    return "";
  }
}

/** Keeps `text` as the draft; a blank one is no draft. */
export function saveNewTaskDraft(text: string) {
  try {
    if (text.trim()) localStorage.setItem(KEY, text);
    else localStorage.removeItem(KEY);
  } catch {
    // Not kept this time; the panel still works.
  }
}

/**
 * Takes the draft away while the task is created from it; the returned function puts it back when that failed,
 * unless a newer one was written in the meantime.
 */
export function takeNewTaskDraft(text: string): () => void {
  saveNewTaskDraft("");
  return () => {
    if (!readNewTaskDraft()) saveNewTaskDraft(text);
  };
}

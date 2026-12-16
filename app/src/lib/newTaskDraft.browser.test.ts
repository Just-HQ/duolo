import { afterEach, describe, expect, it } from "vitest";

import type { IssueDraft } from "./api";
import { onNewTaskDraftBack, readNewTaskDraft, saveNewTaskDraft, takeNewTaskDraft } from "./newTaskDraft";

afterEach(() => localStorage.clear());

const text = (project: string) => readNewTaskDraft(project)?.text ?? "";

describe("new task draft", () => {
  it("keeps the text per project until it is blank", () => {
    expect(readNewTaskDraft("a")).toBeNull();
    saveNewTaskDraft("a", { text: "Fix the login page" });
    saveNewTaskDraft("b", { text: "Add a dark theme" });
    expect(text("a")).toBe("Fix the login page");
    expect(text("b")).toBe("Add a dark theme");
    saveNewTaskDraft("a", { text: "  \n" });
    expect(readNewTaskDraft("a")).toBeNull();
    expect(text("b")).toBe("Add a dark theme");
  });

  it("keeps the issue the text was filled from", () => {
    const issue = { issue: { number: 42 }, prompt: "Fix #42", branchLabel: "fix-42" } as unknown as IssueDraft;
    saveNewTaskDraft("a", { text: "Fix #42", issue: { repo: "/r", draft: issue, filled: "Fix #42" } });
    expect(readNewTaskDraft("a")?.issue).toEqual({ repo: "/r", draft: issue, filled: "Fix #42" });
  });

  it("is gone once taken, and comes back when creating failed", () => {
    saveNewTaskDraft("a", { text: "Fix the login page" });
    const restore = takeNewTaskDraft("a", { text: "Fix the login page" });
    expect(readNewTaskDraft("a")).toBeNull();
    const back: string[] = [];
    const off = onNewTaskDraftBack((project, draft) => back.push(`${project}: ${draft.text}`));
    restore();
    off();
    expect(text("a")).toBe("Fix the login page");
    expect(back).toEqual(["a: Fix the login page"]);
  });

  it("doesn't come back over one written meanwhile", () => {
    const restore = takeNewTaskDraft("a", { text: "Fix the login page" });
    saveNewTaskDraft("a", { text: "Add a dark theme" });
    restore();
    expect(text("a")).toBe("Add a dark theme");
  });

  it("ignores what it can't read", () => {
    localStorage.setItem("duolo.newTaskDrafts", "not json");
    expect(readNewTaskDraft("a")).toBeNull();
    saveNewTaskDraft("a", { text: "Fix the login page" });
    expect(text("a")).toBe("Fix the login page");
  });
});

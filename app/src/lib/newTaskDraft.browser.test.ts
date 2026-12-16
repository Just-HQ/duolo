import { afterEach, describe, expect, it } from "vitest";

import type { IssueDraft } from "./api";
import { readNewTaskDraft, saveNewTaskDraft, takeNewTaskDraft } from "./newTaskDraft";

afterEach(() => localStorage.clear());

const issue: IssueDraft = {
  issue: { number: 42, url: "https://github.com/o/r/issues/42", title: "Fix" },
  prompt: "Fix #42",
  branchLabel: "fix-42",
};

describe("new task draft", () => {
  it("keeps the text until it is blank", () => {
    expect(readNewTaskDraft()).toBeNull();
    saveNewTaskDraft({ project: "a", text: "Fix the login page" });
    expect(readNewTaskDraft()).toEqual({ project: "a", text: "Fix the login page", issue: null });
    saveNewTaskDraft({ project: "a", text: "  \n" });
    expect(readNewTaskDraft()).toBeNull();
  });

  it("keeps the issue the text was filled from", () => {
    saveNewTaskDraft({ project: "a", text: "Fix #42", issue: { repo: "/r", draft: issue, filled: "Fix #42" } });
    expect(readNewTaskDraft()?.issue).toEqual({ repo: "/r", draft: issue, filled: "Fix #42" });
  });

  it("drops an issue it can't read, keeping the text", () => {
    const { branchLabel: _, ...partial } = issue;
    localStorage.setItem("duolo.newTaskDraft", JSON.stringify({ project: "a", text: "Fix #42", issue: { repo: "/r", draft: partial, filled: "Fix #42" } }));
    expect(readNewTaskDraft()).toEqual({ project: "a", text: "Fix #42", issue: null });
    localStorage.setItem("duolo.newTaskDraft", "not json");
    expect(readNewTaskDraft()).toBeNull();
  });

  it("is gone once taken, and comes back when creating failed", () => {
    saveNewTaskDraft({ project: "a", text: "Fix the login page" });
    const restore = takeNewTaskDraft({ project: "a", text: "Fix the login page" });
    expect(readNewTaskDraft()).toBeNull();
    restore();
    expect(readNewTaskDraft()?.text).toBe("Fix the login page");
  });

  it("doesn't come back over one written meanwhile", () => {
    const restore = takeNewTaskDraft({ project: "a", text: "Fix the login page" });
    saveNewTaskDraft({ project: "b", text: "Add a dark theme" });
    restore();
    expect(readNewTaskDraft()?.text).toBe("Add a dark theme");
  });
});

import { afterEach, describe, expect, it } from "vitest";

import { readNewTaskDraft, saveNewTaskDraft, takeNewTaskDraft } from "./newTaskDraft";

afterEach(() => localStorage.clear());

describe("new task draft", () => {
  it("keeps the text until it is blank", () => {
    expect(readNewTaskDraft()).toBe("");
    saveNewTaskDraft("Fix the login page");
    expect(readNewTaskDraft()).toBe("Fix the login page");
    saveNewTaskDraft("  \n");
    expect(readNewTaskDraft()).toBe("");
  });

  it("is gone once taken, and comes back when creating failed", () => {
    saveNewTaskDraft("Fix the login page");
    const restore = takeNewTaskDraft("Fix the login page");
    expect(readNewTaskDraft()).toBe("");
    restore();
    expect(readNewTaskDraft()).toBe("Fix the login page");
  });

  it("doesn't come back over one written meanwhile", () => {
    const restore = takeNewTaskDraft("Fix the login page");
    saveNewTaskDraft("Add a dark theme");
    restore();
    expect(readNewTaskDraft()).toBe("Add a dark theme");
  });
});

import { expect, it } from "vitest";
import type { Project, Task } from "./api";
import { reusableTask, selectAddedProject } from "./newTaskDraft";

it("only reuses a blank task if neither side has launch overrides", () => {
  const blank = {
    untitled: true, repo: "repo", permission: null, account: null,
    agents: [{ role: "writer", kind: "demo", surface: "chat" }],
  } as Task;
  const project = { root: "/work", tasks: [blank] } as Project;
  const opts = { repo: "/work/repo", writer: "demo", surface: "chat" } as const;
  expect(reusableTask(project, "", opts)).toBe(blank);
  expect(reusableTask(project, "", { ...opts, surface: "terminal" })).toBeUndefined();
  for (const override of [{ model: "custom" }, { account: "" }, { account: "second" }, { permission: "full" }] as const) {
    expect(reusableTask(project, "", { ...opts, ...override })).toBeUndefined();
    const pinned = { ...blank, ...override };
    expect(reusableTask({ ...project, tasks: [pinned] }, "", opts)).toBeUndefined();
    expect(reusableTask({ ...project, tasks: [pinned, blank] }, "", opts)).toBe(blank);
  }
});

it("selects the new project without remounting or redirecting a later draft", () => {
  const original = { project: "a", root: "/work/a", visible: true, key: 1 };
  const next: Project = { id: "b", name: "b", root: "/work/b", tasks: [], setup: null };
  expect(selectAddedProject(original, 1, next)).toEqual({ ...original, project: "b", root: "/work/b" });
  const later = { ...original, key: 2 };
  const hidden = { ...original, visible: false };
  expect(selectAddedProject(later, 1, next)).toBe(later);
  expect(selectAddedProject(hidden, 1, next)).toBe(hidden);
  expect(selectAddedProject(null, 1, next)).toBeNull();
});

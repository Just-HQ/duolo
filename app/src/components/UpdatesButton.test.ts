import { expect, it } from "vitest";
import { buttonAction } from "./UpdatesButton";

it("closes an open list before anything else, so closing it never installs Duolo", () => {
  expect(buttonAction(true, 0)).toBe("close");
  expect(buttonAction(true, 2)).toBe("close");
  expect(buttonAction(false, 2)).toBe("open");
  expect(buttonAction(false, 0)).toBe("install");
});

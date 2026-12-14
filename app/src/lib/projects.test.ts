import { expect, it } from "vitest";
import { tildify } from "./projects";

it("writes the home folder as ~ on every system", () => {
  expect(tildify("/Users/me/DuoloProjects")).toBe("~/DuoloProjects");
  expect(tildify("/home/me/code/shop")).toBe("~/code/shop");
  expect(tildify("C:\\Users\\me\\DuoloProjects")).toBe("~\\DuoloProjects");
  expect(tildify("/Users/me")).toBe("~");
  expect(tildify("D:\\code\\shop")).toBe("D:\\code\\shop");
  expect(tildify("/srv/home/me")).toBe("/srv/home/me");
});

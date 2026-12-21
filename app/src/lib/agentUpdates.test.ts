import { expect, it } from "vitest";
import { isOlder, versionFor } from "./agentUpdates";

it("reads only a map's own versions, also for agents named like Object's own properties", () => {
  const latest: Record<string, string> = { toy: "2.2.0" };
  expect(versionFor(latest, "toy")).toBe("2.2.0");
  for (const agent of ["constructor", "__proto__", "toString", "hasOwnProperty"]) {
    expect(versionFor(latest, agent)).toBeUndefined();
  }
  expect(versionFor(JSON.parse('{"__proto__": "1.0.0"}'), "__proto__")).toBe("1.0.0");
  expect(versionFor(undefined, "toy")).toBeUndefined();
});

it("compares versions part by part", () => {
  expect(isOlder("2.1.9", "2.1.10")).toBe(true);
  expect(isOlder("toy-cli 0.130.1", "0.130.1")).toBe(false);
  expect(isOlder("1.0.0", "garbage")).toBe(false);
});

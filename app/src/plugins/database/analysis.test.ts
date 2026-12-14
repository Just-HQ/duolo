import { expect, it } from "vitest";
import { connectionRef, csv, measures, sample } from "./analysis";
import type { DatabaseConnection, DatabaseResult } from "./api";

const connection: DatabaseConnection = {
  name: "Example",
  id: "ref",
  target: { kind: "sqlite", path: "/private/path" },
};
const result: DatabaseResult = {
  columns: ["name", "n", "id", "unknown"],
  rows: Array.from({ length: 12 }, (_, i) => ["row" + i, String(i), "9999999999999999999", null]),
  truncated: false,
  elapsedMs: 32,
  affected: null,
};
const report = { id: "key", sql: "SELECT 1", result, time: 1, reusable: true };

it("only attaches explicitly selected rows and never includes target details", () => {
  expect(JSON.stringify(connectionRef(connection).data)).not.toContain("private");
  expect(sample(connection, report, [4, 7]).rows).toEqual([result.rows[4], result.rows[7]]);
  const data = sample(connection, report, []);
  expect(data.rows.length).toBe(10);
  expect(data.truncated).toBe(true);
  expect(JSON.stringify(data)).not.toContain("private");
  expect(sample(connection, { ...report, result: { ...result, rows: [["x".repeat(4096)]] } }, []).truncated).toBe(true);
});

it("plots finite measures and keeps large identifiers and nulls out of the chart", () => {
  expect(measures(result).map((m) => m.i)).toEqual([1]);
  expect(measures({ ...result, rows: [["label", "", null, "1e400"]] })).toEqual([]);
});

it("quotes CSV fields, neutralizes formula prefixes and respects the selection", () => {
  const data = { ...result, columns: ["key", "value", "n"], rows: [["skip"], ['a,"b"', "=1+1", "-4"]] };
  expect(csv(data, [1])).toBe('\ufeff"key","value","n"\r\n"a,""b""","\'=1+1","-4"');
});

it("keeps a usable first row even with very wide fields and clips at Unicode boundaries", () => {
  const columns = Array.from({ length: 24 }, (_, i) => String(i));
  const row = columns.map(() => "x".repeat(255) + "😀" + "x".repeat(12));
  const data = sample(connection, { ...report, result: { ...result, columns, rows: [row] } }, []);
  expect(data.rows.length).toBe(1);
  expect(data.columns.length).toBeGreaterThan(0);
  expect(data.columns.length).toBe(data.rows[0].length);
  expect(data.truncated).toBe(true);
  expect(data.rows[0][0]).toBe("x".repeat(255) + "…");
  expect(JSON.stringify(data.rows).length).toBeLessThanOrEqual(6000);
});

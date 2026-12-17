import { expect, it } from "vitest";
import { loadConfig } from "../src/config.js";

it("requires a verified connection on both database paths even with legacy SSL flags", () => {
  const env = {
    DATABASE_URL: "postgres://db.example/test?sslmode=disable&ssl=no-verify&application_name=relay",
    DATABASE_TLS_CA_FILE: "/etc/duolo/db root.pem",
  };
  const params = new URL(loadConfig(env).databaseUrl).searchParams;
  expect(params.get("sslmode")).toBe("verify-full");
  expect(params.get("sslrootcert")).toBe(env.DATABASE_TLS_CA_FILE);
  expect(params.get("application_name")).toBe("relay");
  expect(params.has("ssl")).toBe(false);
  expect(() => loadConfig({ ...env, NODE_TLS_REJECT_UNAUTHORIZED: "0" })).toThrow();
  expect(() => loadConfig({ ...env, DATABASE_URL: env.DATABASE_URL + "&host=other" })).toThrow();
});

// Run by script.rs with the plugin installed from the built-in declaration.
import assert from "node:assert/strict";
import { join } from "node:path";
import plugin from "./duolo-hooks.mjs";

assert.equal(plugin.id, "duolo-hooks");
const hooks = {};
const metadata = { filepath: "src/a.rs" };
const input = { questions: [] };
const tool = { sessionID: "s", tool: "question" };
// The same folder through a symlink still counts as this one (where one can be made: else the folder itself).
const link = join(process.cwd(), "self-link");
let directory = link;
try {
  (await import("node:fs")).symlinkSync(process.cwd(), link);
} catch {
  directory = process.cwd();
}
const location = { directory };
const other = { directory: join(location.directory, "other") };
assert.equal(await plugin.setup({ location: other }), undefined);
let signal;
const cleanup = await plugin.setup({
  location,
  tool: { async hook(name, fn) { hooks[name] = fn; } },
  event: {
    async *subscribe(options) {
      signal = options.signal;
      assert.deepEqual(options.types, ["session.created", "permission.asked", "session.execution.failed"]);
      yield { type: "session.created", location: other, data: { sessionID: "unrelated" } };
      yield { type: "session.created", data: { sessionID: "child", parentID: "s" } };
      yield { type: "session.created", location, data: { sessionID: "s" } };
      yield { type: "permission.asked", data: { sessionID: "s", action: "edit", metadata, resources: ["src/*"] } };
      yield { type: "session.execution.failed", data: { sessionID: "s", error: { type: "provider.auth" } } };
    },
  },
});
await new Promise(setImmediate);
await hooks["execute.before"]({ ...tool, tool: "read", id: "ignored", input });
await hooks["execute.after"]({ ...tool, tool: "read", id: "ignored" });
await hooks["execute.before"]({ ...tool, id: "t", input });
await hooks["execute.after"]({ ...tool, id: "t", input, status: "error" });
assert.equal(signal.aborted, false);
cleanup();
assert.equal(signal.aborted, true);

const v1 = await plugin.server();
const send = (type, properties) => v1.event({ event: { type, properties } });
await send("session.created", { info: { id: "child", parentID: "s" } });
await send("session.created", { info: { id: "s" } });
await send("permission.asked", { sessionID: "s", permission: "edit", metadata, patterns: ["src/*"] });
await send("session.error", { sessionID: "s", error: { name: "provider.auth" } });
await v1["tool.execute.before"]({ ...tool, callID: "t" }, { args: input });
await v1["tool.execute.after"]({ ...tool, callID: "t" });

process.env.DUOLO_HOOK_PID = "another-process";
const nested = await import("./duolo-hooks.mjs?nested");
assert.equal(await nested.default.setup({}), undefined);
delete process.env.DUOLO_HOOK_DIR;
delete process.env.DUOLO_HOOK_PID;
const outside = await import("./duolo-hooks.mjs?outside");
assert.equal(await outside.default.setup({}), undefined);

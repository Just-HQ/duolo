// Duolo's hooks, written by Duolo (crates/duolo-agent/src/hooks/script.rs; changes here are written over). Each event
// becomes a file in DUOLO_HOOK_DIR, where Duolo reads it as it reads a hook's. Outside Duolo it does nothing.
import { renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// The events to report, by Duolo's (Claude Code's) names, each with the tools it is for (a regular expression) or
// null. Each is reported as a hook would be: `hook_event_name`, `session_id`, `tool_name`, `tool_input`, `tool_use_id`.
const DUOLO_EVENTS = __DUOLO_EVENTS__;
const DUOLO_DIR = process.env.DUOLO_HOOK_DIR;
// Only the process Duolo started reports: one it starts in turn (a nested run) inherits the variables.
const DUOLO_OWNER = process.env.DUOLO_HOOK_PID;
const DUOLO_MINE = !!DUOLO_DIR && (!DUOLO_OWNER || DUOLO_OWNER === String(process.pid));
if (DUOLO_MINE) process.env.DUOLO_HOOK_PID = String(process.pid);
let duoloSeq = 0;

function duoloWanted(name, tool) {
  if (!DUOLO_MINE || !Object.prototype.hasOwnProperty.call(DUOLO_EVENTS, name)) return false;
  const matcher = DUOLO_EVENTS[name];
  try {
    return matcher == null || (typeof tool === "string" && new RegExp(matcher).test(tool));
  } catch {
    return false;
  }
}

// As duolo_core::hook writes them: `<nanoseconds, 24 digits>-<pid>.json`, renamed into place whole.
function duoloReport(event) {
  try {
    const nanos = BigInt(Date.now()) * 1000000n + BigInt(duoloSeq++ % 1000000);
    const name = `${nanos.toString().padStart(24, "0")}-${process.pid}`;
    const temp = join(DUOLO_DIR, `.${name}.tmp`);
    writeFileSync(temp, JSON.stringify(event));
    renameSync(temp, join(DUOLO_DIR, `${name}.json`));
  } catch {
    // Never in the agent's way.
  }
}

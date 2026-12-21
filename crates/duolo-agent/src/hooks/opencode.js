import { realpathSync } from "node:fs";
import { relative } from "node:path";

// OpenCode V2 sends data on the server stream; V1 passes properties to the event hook.
function duoloEvent({ type, data, properties }) {
  const p = data ?? properties ?? {};
  if (type === "session.created") {
    // Only the top-level session can be resumed by the task.
    const id = p.sessionID ?? p.info?.id;
    if (id && !p.parentID && !p.info?.parentID && duoloWanted("SessionStart")) {
      duoloReport({ hook_event_name: "SessionStart", session_id: id });
    }
  } else if (type === "permission.asked") {
    const tool = p.action ?? p.permission;
    if (!duoloWanted("PermissionRequest", tool)) return;
    const input = { ...p.metadata, patterns: p.resources ?? p.patterns };
    duoloReport({ hook_event_name: "PermissionRequest", session_id: p.sessionID, tool_name: tool, tool_input: input });
  } else if (type === "session.execution.failed" || type === "session.error") {
    const error = data?.error?.type ?? p.error?.name;
    if (error && duoloWanted("StopFailure")) {
      duoloReport({ hook_event_name: "StopFailure", session_id: p.sessionID, error });
    }
  }
}

function duoloTool(name, event, input) {
  if (!duoloWanted(name, event.tool)) return;
  duoloReport({
    hook_event_name: name, session_id: event.sessionID, tool_name: event.tool,
    tool_use_id: event.id ?? event.callID, tool_input: input,
  });
}

export default {
  id: "duolo-hooks",
  async setup(ctx) {
    if (!DUOLO_MINE) return;
    // V2 loads one instance per location, but broadcasts events to every instance on the server.
    // Compared as real paths: OpenCode may report the folder through a symlink (/tmp is /private/tmp on macOS).
    const real = (path) => {
      try {
        return realpathSync(path);
      } catch {
        return path;
      }
    };
    const cwd = real(process.cwd());
    const elsewhere = (location) => location?.directory && relative(cwd, real(location.directory)) !== "";
    if (elsewhere(ctx.location)) return;

    await ctx.tool.hook("execute.before", (event) => duoloTool("PreToolUse", event, event.input));
    await ctx.tool.hook("execute.after", (event) => duoloTool("PostToolUse", event));

    const controller = new AbortController();
    const types = ["session.created", "permission.asked", "session.execution.failed"];
    const events = ctx.event.subscribe({ types, signal: controller.signal });
    void (async () => {
      try {
        for await (const event of events) {
          if (controller.signal.aborted) break;
          if (!elsewhere(event.location ?? event.data?.location)) duoloEvent(event);
        }
      } catch {
        // The plugin unloaded or the server closed the stream.
      }
    })();
    return () => controller.abort();
  },

  // V1 calls server() on the same default export and ignores setup().
  async server() {
    if (!DUOLO_MINE) return {};
    return {
      event: async ({ event }) => duoloEvent(event),
      "tool.execute.before": async (event, output) => duoloTool("PreToolUse", event, output?.args),
      "tool.execute.after": async (event) => duoloTool("PostToolUse", event),
    };
  },
};

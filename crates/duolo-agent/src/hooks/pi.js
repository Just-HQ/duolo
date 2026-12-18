
// Pi: an extension.
export default function (pi) {
  if (!DUOLO_MINE) return;
  pi.on("session_start", (_event, ctx) => {
    const id = ctx?.sessionManager?.getSessionId?.();
    if (id && duoloWanted("SessionStart")) duoloReport({ hook_event_name: "SessionStart", session_id: id });
  });
  const tool = (name, event) => {
    if (!duoloWanted(name, event?.toolName)) return;
    const report = { hook_event_name: name, tool_name: event.toolName, tool_use_id: event.toolCallId };
    if (event.args) report.tool_input = event.args;
    duoloReport(report);
  };
  pi.on("tool_execution_start", (event) => tool("PreToolUse", event));
  pi.on("tool_execution_end", (event) => tool("PostToolUse", event));
}

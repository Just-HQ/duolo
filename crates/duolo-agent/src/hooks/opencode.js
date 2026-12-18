
// OpenCode: a plugin (its `event` hook and the tool hooks).
export const DuoloHooks = async () => {
  if (!DUOLO_MINE) return {};
  const tool = (name, input, output) => {
    if (!duoloWanted(name, input?.tool)) return;
    const event = { hook_event_name: name, session_id: input.sessionID, tool_name: input.tool, tool_use_id: input.callID };
    if (output?.args) event.tool_input = output.args;
    duoloReport(event);
  };
  return {
    event: async ({ event }) => {
      const p = event?.properties ?? {};
      // A subagent's session has a parent: not the one the task resumes.
      if (event?.type === "session.created" && p.info?.id && !p.info.parentID && duoloWanted("SessionStart")) {
        duoloReport({ hook_event_name: "SessionStart", session_id: p.info.id });
      } else if (event?.type === "permission.asked" && duoloWanted("PermissionRequest", p.permission)) {
        const input = { ...(p.metadata ?? {}), patterns: p.patterns };
        duoloReport({ hook_event_name: "PermissionRequest", session_id: p.sessionID, tool_name: p.permission, tool_input: input });
      } else if (event?.type === "session.error" && p.error?.name && duoloWanted("StopFailure")) {
        duoloReport({ hook_event_name: "StopFailure", session_id: p.sessionID, error: p.error.name });
      }
    },
    "tool.execute.before": async (input, output) => tool("PreToolUse", input, output),
    "tool.execute.after": async (input) => tool("PostToolUse", input),
  };
};

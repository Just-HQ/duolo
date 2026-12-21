import { DatabaseTask } from "./DatabaseTask";
import type { PluginWindowProps } from "../../ui";
import { DatabaseDialog } from "./DatabaseDialog";

/** The windows this plugin draws, by the names its manifest gives them (`plugins/views.tsx`). */
export const views = {
  // For a project, from its menu or one of its tasks; for every connection, from the top of the sidebar.
  database: ({ ctx, project, projects, task, onDone }: PluginWindowProps) => (
    <DatabaseDialog ctx={ctx} project={project ?? null} projects={projects} initialTask={task ?? null} onDone={onDone} />
  ),
};
export const taskViews = { database: DatabaseTask };

import { useState } from "react";
import { Cpu, X } from "lucide-react";

import { useT } from "../i18n";
import type { Task } from "../lib/api";
import { pluginName } from "../lib/plugins";

/** Notes closed (task:event), remembered on this computer only. */
const KEY = "duolo.modelNote.dismissed";

function dismissed(): string[] {
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(saved) ? saved.filter((s): s is string => typeof s === "string") : [];
  } catch {
    return [];
  }
}

function dismiss(id: string) {
  try {
    localStorage.setItem(KEY, JSON.stringify([...dismissed(), id].slice(-100)));
  } catch {
    // Not remembered: shown again next time.
  }
}

/** The task's writer runs on its own default model: the one chosen isn't one it offers, or it refused it (closable). */
export function ModelNoteBar({ task }: { task: Task }) {
  const t = useT();
  const note = task.modelNote;
  const id = note ? `${task.id}:${note.seq}` : "";
  const [closed, setClosed] = useState(() => dismissed());
  if (!note || closed.includes(id)) return null;
  return (
    <div className="fresh-session" role="status">
      <Cpu size={14} strokeWidth={1.75} className="dim" />
      <span className="grow">{t("model.unavailable", { model: note.model, agent: pluginName(note.agent) })}</span>
      <button
        className="icon-btn"
        title={t("freshSession.dismiss")}
        aria-label={t("freshSession.dismiss")}
        onClick={() => {
          dismiss(id);
          setClosed((c) => [...c, id]);
        }}
      >
        <X size={14} strokeWidth={1.75} />
      </button>
    </div>
  );
}

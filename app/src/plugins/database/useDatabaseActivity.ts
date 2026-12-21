import { useCallback, useEffect, useRef, useState } from "react";
import { errorMessage, useT } from "../../i18n";
import type { PluginTaskProps } from "../../ui";
import type { DatabaseApi, DatabaseActivity, DatabaseAccess, DatabaseConnection } from "./api";

type Entries = [DatabaseConnection, DatabaseAccess][];
const empty: DatabaseActivity = { pending: null, records: [] };

export function useDatabaseActivity(
  db: DatabaseApi,
  { project, task, open, activityRevision }: PluginTaskProps,
  invalidate: (ids: string[]) => void,
  setError: (message: string) => void,
) {
  const t = useT();
  const [entries, setEntries] = useState<Entries>([]);
  const [listError, setListError] = useState("");
  const [activity, setActivity] = useState(empty);
  const [revision, setRevision] = useState(0);
  const refresh = useCallback(() => setRevision((v) => v + 1), []);
  const targets = useRef(new Map<string, string>());

  // Any change: a connection may be linked to several projects, and the window for every connection changes
  // any of them. Only the user's own changes send it, so refreshing each time costs little.
  useEffect(() => {
    window.addEventListener("duolo:connections-changed", refresh);
    return () => window.removeEventListener("duolo:connections-changed", refresh);
  }, [refresh]);
  useEffect(() => {
    let live = true;
    db.list(project, task).then(
      (list) => {
        if (!live) return;
        setListError("");
        const next = new Map(list.map(([c]) => [c.id, JSON.stringify(c.target)]));
        const changed = [...targets.current].filter(([key, value]) => next.get(key) !== value).map(([key]) => key);
        targets.current = next;
        if (changed.length) {
          invalidate(changed);
          setActivity(empty);
        }
        // Preserve an opaque generation even if an external edit reused a connection ID.
        setEntries((old) =>
          list.map(([c, access]) => {
            const previous = old.find(([v]) => v.id === c.id)?.[0];
            const generation = (previous?.generation ?? 0) + (changed.includes(c.id) ? 1 : 0);
            return [{ ...c, generation }, access];
          }),
        );
      },
      (e) => {
        if (!live) return;
        // Only a successful list can establish that a connection was retired.
        setListError(errorMessage(t, e));
      },
    );
    return () => {
      live = false;
    };
  }, [db, task, project, revision, open, t, invalidate]);

  useEffect(() => {
    if (listError || !entries.length) return;
    let live = true;
    let timer: number | undefined;
    async function update() {
      try {
        const next = await db.activity(project, task);
        if (!live) return;
        setActivity(next);
        if (next.pending && next.expiresInMs != null) timer = window.setTimeout(update, next.expiresInMs + 100);
      } catch (e) {
        if (live && open) setError(errorMessage(t, e));
      }
    }
    void update();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [db, entries, open, project, task, t, activityRevision, listError]);

  return { entries, listError, activity, setActivity, targets, refresh };
}

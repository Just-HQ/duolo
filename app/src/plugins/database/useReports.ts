import { useCallback, useRef, useState } from "react";
import { errorMessage, useT } from "../../i18n";
import type { DatabaseApi, DatabaseActivity } from "./api";
import type { Report } from "./analysis";

type Item = DatabaseActivity["records"][number];
export function useReports(db: DatabaseApi, project: string, task: number, setError: (message: string) => void) {
  const t = useT();
  const [reports, setReports] = useState<Record<string, Report>>({});
  const [editors, setEditors] = useState<Record<string, string>>({});
  // Store indices only. Loading another snapshot must never expand a previous selection.
  const selections = useRef(new Map<string, { connection: string; indices: number[] }>());
  const selectRows = (connection: string, report: Report, indices: number[]) => {
    const saved = selections.current;
    saved.delete(report.id);
    if (indices.length) saved.set(report.id, { connection, indices });
    setReports((old) => (old[connection]?.id === report.id ? { ...old, [connection]: { ...report, selected: indices } } : old));
  };
  const loading = useRef(0);
  const pane = useRef<HTMLDivElement>(null);
  const load = useCallback(
    async (item: Item): Promise<Report> => {
      const record = item.record;
      const result = await db.snapshot(project, task, record.id);
      if (!result) throw new Error(t("db.expired"));
      return {
        id: record.id,
        selected: selections.current.get(record.id)?.indices,
        time: record.time,
        sql: record.sql,
        result,
        reusable: record.action === "query" && record.complete && !record.parameterized,
        incompleteSql: !record.complete,
        parameterized: record.parameterized,
      };
    },
    [db, project, task, t],
  );

  const invalidate = useCallback((changed: string[]) => {
    loading.current++;
    for (const [record, selection] of selections.current)
      if (changed.includes(selection.connection)) selections.current.delete(record);
    setReports((old) => Object.fromEntries(Object.entries(old).filter(([id]) => !changed.includes(id))));
    setEditors((old) => Object.fromEntries(Object.entries(old).filter(([id]) => !changed.includes(id))));
  }, []);
  const show = useCallback(
    async (item: Item) => {
      const ticket = ++loading.current;
      try {
        const data = await load(item);
        if (loading.current !== ticket) return;
        pane.current?.scrollTo(0, 0);
        setReports((old) => (old[item.connection]?.id === data.id ? old : { ...old, [item.connection]: data }));
        setError("");
      } catch (e) {
        if (loading.current === ticket) setError(errorMessage(t, e));
      }
    },
    [load, t],
  );

  const pruneSelections = useCallback((records: Item[]) => {
    const available = new Set(records.filter((item) => item.available).map((item) => item.record.id));
    for (const id of selections.current.keys()) if (!available.has(id)) selections.current.delete(id);
  }, []);
  return { selectRows, pruneSelections, reports, setReports, editors, setEditors, loading, pane, load, show, invalidate };
}

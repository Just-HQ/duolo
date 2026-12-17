import { useEffect, useMemo, useRef, useState } from "react";
import { Check, History, RefreshCw } from "lucide-react";
import { errorMessage, useI18n } from "../i18n";
import { api, type HistoricalSession, type Project, type Repo } from "../lib/api";
import { useModalFocus } from "../lib/modal";
import { AgentIcon } from "./AgentIcon";

interface Props {
  project: string;
  projects: Project[];
  preferred?: string;
  repo?: string | null;
  onProject(id: string, kind: string): void;
  onClose(): void;
  onImported(task: number): Promise<void>;
}

const PAGE = 50;

export function SessionHistoryDialog(props: Props) {
  const { project, projects, onClose } = props;
  const { locale, t } = useI18n();
  const input = useRef<HTMLInputElement>(null);
  useModalFocus(input);
  const current = projects.find((p) => p.id === project);
  const [repos, setRepos] = useState<Repo[]>([]);
  const [agents, setAgents] = useState<[string, string][]>([]);
  const [kind, setKind] = useState("");
  const [repo, setRepo] = useState<string | null>(null);
  const [rows, setRows] = useState<HistoricalSession[] | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState("");
  const [limit, setLimit] = useState(PAGE);
  const [busy, setBusy] = useState(false);
  const [revision, setRevision] = useState(0);
  const initial = useRef({ kind: props.preferred, repo: props.repo });
  const date = useMemo(() => new Intl.DateTimeFormat(locale, { dateStyle: "medium", timeStyle: "short" }), [locale]);

  useEffect(() => {
    let active = true;
    Promise.all([api.historyAgents(project), api.projectRepos(project)]).then(([installed, all]) => {
      if (!active) return;
      const nested = all.filter((r) => r.name);
      setRepos(nested);
      setRepo(nested.find((r) => r.path === initial.current.repo)?.path ?? null);
      setAgents(installed);
      setKind(installed.find(([id]) => id === initial.current.kind)?.[0] ?? installed[0]?.[0] ?? "");
      if (!installed.length) setRows([]);
    }, (err) => { if (active) setError(err); });
    return () => { active = false; };
  }, [project, revision]);

  useEffect(() => {
    if (!kind) return;
    let active = true;
    setRows(null);
    setSelected("");
    setError(null);
    setLimit(PAGE);
    api.sessionHistory(project, repo, kind).then(
      (sessions) => { if (active) setRows(sessions); },
      (err) => { if (active) setError(err); },
    );
    return () => { active = false; };
  }, [project, repo, kind]);

  const matches = useMemo(() => {
    const needle = query.trim().toLowerCase();
    return (rows ?? []).filter((row) => row.title.toLowerCase().includes(needle) || row.id.toLowerCase().includes(needle));
  }, [query, rows]);
  const refresh = () => {
    initial.current = { kind, repo };
    setRows(null);
    setError(null);
    setSelected("");
    setKind("");
    setRevision((r) => r + 1);
  };
  const resume = async () => {
    setBusy(true);
    try {
      await props.onImported(await api.importSession(project, repo, kind, selected));
    } catch (err) {
      setError(err);
      setBusy(false);
    }
  };
  const close = () => { if (!busy) onClose(); };
  return (
    <div className="scrim" onMouseDown={close} onKeyDown={(e) => {
      if (e.key === "Escape" && !e.nativeEvent.isComposing) close();
    }}>
      <div className="dialog session-history" role="dialog" aria-labelledby="history-title" onMouseDown={(e) => e.stopPropagation()}>
        <div className="history-bar">
          <History size={16} />
          <h2 className="grow" id="history-title">{t("history.title")}</h2>
          <button className="icon-btn" title={t("changes.refresh")} disabled={busy || (!rows && !error)} onClick={refresh}>
            <RefreshCw size={14} />
          </button>
        </div>
        <div className="history-bar">
          <select className="text-input" aria-label={t("newTask.project")} disabled={busy} value={project} onChange={(e) => props.onProject(e.target.value, kind)}>
            {projects.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
          </select>
          {repos.length > 0 && (
            <select className="text-input" aria-label={t("newTask.repo")} disabled={busy} value={repo ?? ""} onChange={(e) => setRepo(e.target.value || null)}>
              <option value="">{current?.name}</option>
              {repos.map((r) => <option key={r.path} value={r.path}>{r.name}</option>)}
            </select>
          )}
          {kind && <AgentIcon kind={kind} size={16} />}
          <select className="text-input" aria-label={t("automation.agent")} disabled={busy || !kind} value={kind} onChange={(e) => setKind(e.target.value)}>
            {agents.map(([id, name]) => <option key={id} value={id}>{name}</option>)}
          </select>
        </div>
        <input type="search" className="text-input" ref={input} placeholder={t("history.search")} value={query}
          disabled={busy} onChange={(e) => { setQuery(e.target.value); setLimit(PAGE); setSelected(""); }} />
        <div className="history-list" key={JSON.stringify([kind, repo, query])}>
          {error != null ? <p role="alert">{errorMessage(t, error)}</p>
            : !rows ? <p role="status">{t("changes.loading")}</p>
            : !rows.length ? <p>{t(agents.length ? "history.empty" : "history.noAgents")}</p>
            : !matches.length ? <p>{t("settings.noMatch")}</p>
            : matches.slice(0, limit).map((row) => (
              <button key={row.id} className="history-row" disabled={busy} aria-pressed={selected === row.id}
                onClick={() => setSelected(row.id)} title={row.title}>
                <span className="grow">
                  <span className="ellipsis">{row.title}</span>
                  {row.title !== row.id && <small className="ellipsis">{row.id}</small>}
                </span>
                {row.updated > 0 && row.updated <= 8.64e12 && <time>{date.format(row.updated * 1000)}</time>}
                {selected === row.id && <Check size={15} />}
              </button>
            ))}
          {!error && matches.length > limit && (
            <button className="btn" onClick={() => setLimit(limit + PAGE)}>{t("common.more")}</button>
          )}
        </div>
        <div className="history-note">
          <p>{t("history.inPlace")}</p>
          <p className="selectable">{repo ?? current?.root}</p>
        </div>
        <div className="dialog-actions">
          <button className="btn" disabled={busy} onClick={close}>{t("common.cancel")}</button>
          <button className="btn primary" disabled={busy || !!error || !current || !selected} onClick={() => void resume()}>
            {t(busy ? "common.pleaseWait" : "history.resume")}
          </button>
        </div>
      </div>
    </div>
  );
}

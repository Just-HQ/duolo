import { useEffect, useRef, useState, type ReactNode } from "react";
import { ArrowUpRight, Bell, ChevronRight } from "lucide-react";
import { useT } from "../i18n";
import { api, type Agent } from "../lib/api";
import { terminalFor } from "../lib/terminals";
import { useReferences, useTaskContext } from "./TaskContext";

/** The same task-local activities appear beside the chat composer and in the terminal footer. */
export function TaskActivity() {
  const t = useT();
  const { sources, active, setActive } = useTaskContext();
  const items = Object.entries(sources)
    .filter(([id, s]) => s.activity && active !== id)
    .map(([id, s]) => ({ id, label: [s.title, s.activity].join(" · "), attention: s.attention }))
    .sort((a, b) => Number(!!b.attention) - Number(!!a.attention));
  const [first, ...rest] = items;
  const [expanded, setExpanded] = useState(false);
  const group = useRef<HTMLDivElement>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!expanded) return;
    if (!rest.length) {
      setExpanded(false);
      return;
    }
    const outside = (e: Event) => {
      if (!group.current?.contains(e.target as Node)) setExpanded(false);
    };
    window.addEventListener("pointerdown", outside);
    window.addEventListener("focusin", outside);
    return () => {
      window.removeEventListener("pointerdown", outside);
      window.removeEventListener("focusin", outside);
    };
  }, [expanded, rest.length]);
  if (!first) return null;
  const open = (id: string) => {
    setExpanded(false);
    setActive(id);
  };
  return (
    <div
      className="task-activity"
      ref={group}
      onKeyDown={(e) => {
        if (expanded && e.key === "Escape") {
          e.stopPropagation();
          setExpanded(false);
          toggle.current?.focus();
        }
      }}
    >
      <button
        type="button"
        className={`ctx-activity ${first.attention ? "is-pending" : ""}`}
        title={first.label}
        aria-label={first.label}
        onClick={() => open(first.id)}
      >
        <Bell size={14} />
        <span className="ellipsis">{first.label}</span>
        <ChevronRight size={13} />
      </button>
      {!!rest.length && (
        <button
          ref={toggle}
          type="button"
          className="activity-more"
          title={t("common.more")}
          aria-label={t("common.more")}
          aria-expanded={expanded}
          onClick={(e) => {
            e.currentTarget.focus();
            setExpanded(!expanded);
          }}
        >
          +{rest.length}
        </button>
      )}
      {expanded && !!rest.length && (
        <div className="menu activity-list">
          {rest.map(({ id, label, attention }) => (
            <button key={id} type="button" className={`menu-item ${attention ? "need" : ""}`} onClick={() => open(id)}>
              {label}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/** Keep tools and actions reachable while the selection uses the remaining width. */
export function TaskFooter({ tools, children, actions }: { tools: ReactNode; children?: ReactNode; actions?: ReactNode }) {
  return (
    <footer className="task-footer">
      <div className="task-footer-main">
        {tools}
        {children}
        {actions}
      </div>
      <TaskActivity />
    </footer>
  );
}

export function TerminalFooter({ agent, onError }: { agent: Agent; onError(err: unknown): void }) {
  const t = useT();
  const { task, refs, take, unavailable } = useTaskContext();
  const key = { task: task.id, agent: agent.id };
  const focus = () => terminalFor(key)?.term.focus();
  const picker = useReferences({ returnFocus: focus });
  const [busy, setBusy] = useState(false);
  const ready = !unavailable && agent.status === "idle" && agent.session != null && !agent.setup;
  const insert = async () => {
    if (!ready || busy || !refs.length || agent.session == null) return;
    picker.close();
    setBusy(true);
    const restore = take();
    try {
      await api.insertContext(key, agent.session, refs);
      focus();
    } catch (err) {
      restore();
      onError(err);
    } finally {
      setBusy(false);
    }
  };
  return (
    <TaskFooter
      tools={picker.button}
      actions={
        !!refs.length && (
          <span title={unavailable || t(ready ? "context.insert" : "error.contextWait")}>
            <button
              type="button"
              className="btn small ctx-insert"
              aria-label={t("context.insert")}
              disabled={!ready || busy}
              onClick={() => void insert()}
            >
              <span>{t("context.insert")}</span>
              <ArrowUpRight size={14} />
            </button>
          </span>
        )
      }
    >
      {picker.bar}
    </TaskFooter>
  );
}

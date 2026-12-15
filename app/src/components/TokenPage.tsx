import { useCallback, useEffect, useRef, useState } from "react";
import { RefreshCw } from "lucide-react";

import { useI18n } from "../i18n";
import { api, type TokenReport, type Tokens } from "../lib/api";
import { pollVisible } from "../lib/visibility";
import { AgentIcon } from "./AgentIcon";

/** The periods to pick from, in days (1: the last 24 hours, by the hour). */
const PERIODS = [1, 7, 30, 90] as const;
const PERIOD_KEY = "duolo.tokenPeriod";
/** While the page is open it asks again this often: the agents keep writing, and the backend reads only what's new. */
const POLL_MS = 60_000;
/** An agent whose plugin has no color of its own gets one of these, in order. */
const SERIES = ["var(--write)", "var(--review)", "var(--pass)", "var(--need)", "var(--orange)", "var(--idle)"];
/** The kinds of tokens, in the order of the bar and the legend. */
const KINDS = ["input", "cacheRead", "cacheWrite", "output"] as const;
const KIND_LABELS = {
  input: "tokens.kind.input",
  cacheRead: "tokens.kind.cacheRead",
  cacheWrite: "tokens.kind.cacheWrite",
  output: "tokens.kind.output",
} as const;

const total = (t: Tokens) => t.input + t.cacheRead + t.cacheWrite + t.output;

function savedPeriod(): number {
  try {
    const saved = Number(localStorage.getItem(PERIOD_KEY));
    return (PERIODS as readonly number[]).includes(saved) ? saved : 7;
  } catch {
    return 7;
  }
}

/**
 * The token usage page (plugin `duolo.token-usage`, opened from the top of the sidebar): how many tokens the agents on
 * this computer used, read from their own session records the way T3 Code's usage page counts them: the total and its
 * kinds, hour by hour or day by day per agent, and per model.
 */
export function TokenPage({ onError }: { onError(err: unknown): void }) {
  const { t, locale } = useI18n();
  const [days, setDays] = useState(savedPeriod);
  const [report, setReport] = useState<TokenReport | null>(null);
  const [loading, setLoading] = useState(true);
  // The latest question asked, polled or refreshed: an answer to an earlier one (another period) is dropped.
  const latest = useRef(0);
  const load = useCallback(() => {
    const asked = ++latest.current;
    setLoading(true);
    api.tokenUsage(days).then(
      (r) => asked === latest.current && setReport(r),
      (err) => asked === latest.current && onError(err),
    ).finally(() => asked === latest.current && setLoading(false));
  }, [days, onError]);
  useEffect(() => {
    const stopPolling = pollVisible(load, POLL_MS);
    return () => {
      latest.current++;
      stopPolling();
    };
  }, [load]);
  const pick = (period: number) => {
    setDays(period);
    try {
      localStorage.setItem(PERIOD_KEY, String(period));
    } catch {
      // Picked again next time.
    }
  };

  const number = new Intl.NumberFormat(locale, { notation: "compact", maximumSignificantDigits: 3 });
  const exact = new Intl.NumberFormat(locale);
  const shown = report?.days === days ? report : null;
  const colors = shown?.agents.map((a, i) => a.color ?? SERIES[i % SERIES.length]) ?? [];
  const sum = shown ? total(shown.total) : 0;
  const peak = Math.max(1, ...(shown?.buckets.map((b) => b.agents.reduce((a, n) => a + n, 0)) ?? [0]));
  const label = (start: number) =>
    new Date(start * 1000).toLocaleString(locale, shown?.hourly ? { hour: "numeric" } : { month: "numeric", day: "numeric" });
  const longLabel = (start: number) =>
    new Date(start * 1000).toLocaleString(
      locale,
      shown?.hourly ? { weekday: "short", hour: "numeric", minute: "2-digit" } : { weekday: "short", month: "long", day: "numeric" },
    );
  // Label about six bars, the last always.
  const every = Math.max(1, Math.ceil((shown?.buckets.length ?? 1) / 6));

  return (
    <div className="automations-page token-page">
      <div className="topbar" data-tauri-drag-region />
      <div className="automations-scroll">
        <div className="automations-body token-body">
          <div className="automations-head">
            <h1 className="grow">{t("tokens.title")}</h1>
            <div className="token-periods" role="tablist">
              {PERIODS.map((period) => (
                <button
                  key={period}
                  role="tab"
                  aria-selected={period === days}
                  className={period === days ? "is-on" : undefined}
                  onClick={() => pick(period)}
                >
                  {period === 1 ? t("tokens.period.day") : t("tokens.period.days", { n: period })}
                </button>
              ))}
            </div>
            <button
              className="icon-btn"
              title={t("tokens.refresh")}
              aria-label={t("tokens.refresh")}
              disabled={loading}
              onClick={() => load()}
            >
              <RefreshCw size={14} strokeWidth={1.75} className={loading ? "spin" : undefined} />
            </button>
          </div>
          <p className="automation-note">{t("tokens.note")}</p>

          {!shown ? (
            <div className="automations-empty">{t("tokens.reading")}</div>
          ) : sum === 0 ? (
            <div className="automations-empty">{t("tokens.empty")}</div>
          ) : (
            <>
              <section className="token-summary">
                <div className="dim">{t("tokens.processed")}</div>
                <div className="token-total">
                  <strong title={exact.format(sum)}>{number.format(sum)}</strong>
                  <span className="dim">{t("tokens.sessions", { count: shown.sessions })}</span>
                </div>
                <div className="token-kinds-bar">
                  {KINDS.map((kind) =>
                    shown.total[kind] > 0 ? (
                      <span key={kind} className={`token-kind-${kind}`} style={{ flexGrow: shown.total[kind] }} />
                    ) : null,
                  )}
                </div>
                <div className="token-kinds">
                  {KINDS.map((kind) => (
                    <div key={kind} className="token-kind">
                      <span className={`token-swatch token-kind-${kind}`} />
                      <span className="grow dim">{t(KIND_LABELS[kind])}</span>
                      <span title={exact.format(shown.total[kind])}>{number.format(shown.total[kind])}</span>
                    </div>
                  ))}
                </div>
              </section>

              <section className="token-section">
                <div className="token-section-head">
                  <span className="grow dim">{shown.hourly ? t("tokens.byHour") : t("tokens.byDay")}</span>
                  {shown.agents.map((agent, i) => (
                    <span key={agent.agent} className="token-legend">
                      <span className="token-dot" style={{ background: colors[i] }} />
                      {agent.name}
                    </span>
                  ))}
                </div>
                <div className="token-chart" style={{ gridTemplateColumns: `repeat(${shown.buckets.length}, minmax(0, 1fr))` }}>
                  {shown.buckets.map((bucket, b) => {
                    const used = bucket.agents.reduce((a, n) => a + n, 0);
                    const tip = [
                      `${longLabel(bucket.start)}: ${exact.format(used)}`,
                      ...shown.agents.map((a, i) => bucket.agents[i] > 0 && `${a.name}: ${exact.format(bucket.agents[i])}`),
                    ].filter(Boolean).join("\n");
                    const last = b === shown.buckets.length - 1;
                    return (
                      <div key={bucket.start} className="token-col" title={tip}>
                        <div className="token-stack" style={{ height: `${(used / peak) * 100}%` }}>
                          {bucket.agents.map((n, i) =>
                            n > 0 ? <span key={i} style={{ flexGrow: n, background: colors[i] }} /> : null,
                          )}
                        </div>
                        <span className={`token-axis ${last ? "is-last" : ""}`}>
                          {(shown.buckets.length - 1 - b) % every === 0 ? label(bucket.start) : ""}
                        </span>
                      </div>
                    );
                  })}
                </div>
              </section>

              <section className="token-section">
                <div className="token-section-head dim">{t("tokens.byAgent")}</div>
                {shown.agents.map((agent, i) => {
                  const used = total(agent.tokens);
                  return (
                    <div key={agent.agent} className="token-row">
                      <AgentIcon kind={agent.agent} size={16} />
                      <span className="grow ellipsis">
                        {agent.name}
                        <span className="dim"> · {t("tokens.sessions", { count: agent.sessions })}</span>
                      </span>
                      <span className="token-share">
                        <span style={{ width: `${(used / sum) * 100}%`, background: colors[i] }} />
                      </span>
                      <span className="dim token-pct">{Math.round((used / sum) * 100)}%</span>
                      <span className="token-num" title={exact.format(used)}>{number.format(used)}</span>
                    </div>
                  );
                })}
              </section>

              <section className="token-section">
                <div className="token-section-head dim">{t("tokens.byModel")}</div>
                {shown.models.map((model) => {
                  const used = total(model.tokens);
                  const i = shown.agents.findIndex((a) => a.agent === model.agent);
                  return (
                    <div
                      key={`${model.agent}:${model.model}`}
                      className="token-row"
                      title={KINDS.map((k) => `${t(KIND_LABELS[k])}: ${exact.format(model.tokens[k])}`).join("\n")}
                    >
                      <span className="token-dot" style={{ background: colors[i] }} />
                      <span className="grow ellipsis mono">{model.model}</span>
                      <span className="dim token-pct">{Math.round((used / sum) * 100)}%</span>
                      <span className="token-num" title={exact.format(used)}>{number.format(used)}</span>
                    </div>
                  );
                })}
              </section>
            </>
          )}
        </div>
      </div>
    </div>
  );
}

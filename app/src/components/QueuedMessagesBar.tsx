import { useEffect, useState } from "react";
import { Hourglass, Send, TriangleAlert, X } from "lucide-react";

import { useT } from "../i18n";
import { api, type Agent } from "../lib/api";

/**
 * Shown when messages are queued in Duolo waiting to be delivered to this agent (because the terminal input box is
 * held by a draft, or the agent is starting or waiting on a dialog). Lets the user send now (with an explicit
 * warning that anything left in the input box will be sent with it) or cancel them.
 */
export function QueuedMessagesBar({
  task,
  agent,
  onError,
}: {
  task: number;
  agent: Agent;
  onError(err: unknown): void;
}) {
  const t = useT();
  const [busy, setBusy] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const count = agent.queuedMessages ?? 0;
  const held = !!agent.inputHeld;

  useEffect(() => {
    if (!held || count <= 0) setConfirming(false);
  }, [held, count]);

  if (count <= 0) return null;

  const ref = { task, agent: agent.id };
  const run = (action: () => Promise<void>) => {
    setBusy(true);
    action()
      .then(() => setConfirming(false))
      .catch(onError)
      .finally(() => setBusy(false));
  };

  if (held && confirming) {
    return (
      <div className="fresh-session" role="status">
        <TriangleAlert size={14} strokeWidth={1.75} className="dim" />
        <span className="grow">{t("queued.confirmHeld")}</span>
        <button className="btn small" onClick={() => run(() => api.flushQueued(ref))} disabled={busy}>
          <Send size={12} strokeWidth={1.75} />
          {t("queued.sendAnyway")}
        </button>
        <button className="btn small" onClick={() => setConfirming(false)} disabled={busy}>
          {t("common.cancel")}
        </button>
      </div>
    );
  }

  return (
    <div className="fresh-session" role="status">
      <Hourglass size={14} strokeWidth={1.75} className="dim" />
      <span className="grow">{t(held ? "queued.held" : "queued.waiting", { n: count })}</span>
      {held && (
        <button className="btn small" onClick={() => setConfirming(true)} disabled={busy}>
          <Send size={12} strokeWidth={1.75} />
          {t("queued.sendNow")}
        </button>
      )}
      <button
        className="icon-btn"
        title={t("queued.cancel")}
        aria-label={t("queued.cancel")}
        disabled={busy}
        onClick={() => run(() => api.clearQueued(ref))}
      >
        <X size={14} strokeWidth={1.75} />
      </button>
    </div>
  );
}

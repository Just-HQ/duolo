import { useEffect, useMemo, useRef, useState } from "react";
import { ExternalLink, MessageSquare, Newspaper, Settings, X } from "lucide-react";
import { errorMessage, useT } from "../../i18n";
import type { PluginWindowProps } from "../../ui";
import { communityApi, type Status } from "./api";
import { Chat, forgetAccount } from "./Chat";
import { Headlines } from "./Headlines";
import { SignIn } from "./SignIn";
import "./community.css";

type Tab = "chat" | "news";
/** The tab shown, kept while Duolo runs. */
let lastTab: Tab = "chat";
/** Who was signed in when the panel last asked (`null` for no one): what the chat keeps is theirs. */
let account: string | null | undefined;

/** ReadmeX's community, docked at the right of the main window (docs/readmex-community.md): one community's group
 *  chat, and ReadmeX's AI headlines. */
export function CommunityPanel({ ctx, onDone }: PluginWindowProps) {
  const t = useT();
  const api = useMemo(() => communityApi(ctx), [ctx]);
  const [status, setStatusState] = useState<Status | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [tab, setTabState] = useState<Tab>(lastTab);
  const [settings, setSettings] = useState(false);
  const [signingIn, setSigningIn] = useState(false);
  const [title, setTitle] = useState<string | null>(null);
  const setTab = (next: Tab) => {
    lastTab = next;
    setTabState(next);
  };
  const setStatus = (next: Status) => {
    if (account !== undefined && account !== (next.user?.username ?? null)) forgetAccount();
    account = next.user?.username ?? null;
    setStatusState(next);
  };

  const load = () => {
    setError(null);
    api.status().then(setStatus, (e) => setError(errorMessage(t, e)));
  };
  useEffect(load, [api]);

  const signedIn = (next: Status) => {
    setStatus(next);
    setSigningIn(false);
  };

  return (
    <div className="community">
      <header className="community-head">
        <div className="community-tabs" role="tablist">
          <button role="tab" aria-selected={tab === "chat"} className={tab === "chat" ? "is-on" : ""} onClick={() => setTab("chat")}>
            <MessageSquare size={13} strokeWidth={1.75} />
            <span className="community-tab-name">{title ?? t("community.chat")}</span>
          </button>
          <button role="tab" aria-selected={tab === "news"} className={tab === "news" ? "is-on" : ""} onClick={() => setTab("news")}>
            <Newspaper size={13} strokeWidth={1.75} />
            <span>{t("community.headlines")}</span>
          </button>
        </div>
        <div className="community-head-actions">
          {status && (
            <button
              className="icon-btn"
              title={t("community.openSite")}
              aria-label={t("community.openSite")}
              onClick={() => void api.open(`${status.origin}/c/${status.community}`).catch(() => {})}
            >
              <ExternalLink size={14} strokeWidth={1.75} />
            </button>
          )}
          <button
            className={`icon-btn ${settings ? "strong" : ""}`}
            title={t("community.settings")}
            aria-label={t("community.settings")}
            aria-expanded={settings}
            onClick={() => setSettings((s) => !s)}
          >
            <Settings size={14} strokeWidth={1.75} />
          </button>
          <button className="icon-btn" title={t("common.collapse")} aria-label={t("common.collapse")} onClick={onDone}>
            <X size={14} strokeWidth={1.75} />
          </button>
        </div>
      </header>
      {settings && status && (
        <CommunitySettings
          status={status}
          api={api}
          onStatus={(next) => {
            setStatus(next);
            setSettings(false);
          }}
          onSignIn={() => {
            setSettings(false);
            setSigningIn(true);
            setTab("chat");
          }}
        />
      )}
      {error ? (
        <div className="community-empty">
          <p>{error}</p>
          <button className="btn small" onClick={load}>{t("community.retry")}</button>
        </div>
      ) : !status ? (
        <div className="community-empty dim">{t("common.pleaseWait")}</div>
      ) : tab === "news" ? (
        <Headlines api={api} />
      ) : signingIn ? (
        <SignIn api={api} origin={status.origin} onDone={signedIn} onCancel={() => setSigningIn(false)} />
      ) : (
        <Chat
          key={`${status.community}:${status.user?.username ?? ""}`}
          api={api}
          status={status}
          onTitle={setTitle}
          onSignIn={() => setSigningIn(true)}
          onSignedOut={load}
        />
      )}
    </div>
  );
}

function CommunitySettings({ status, api, onStatus, onSignIn }: {
  status: Status;
  api: ReturnType<typeof communityApi>;
  onStatus(next: Status): void;
  onSignIn(): void;
}) {
  const t = useT();
  const [slug, setSlug] = useState(status.community);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const run = (action: () => Promise<Status>) => {
    setBusy(true);
    setError(null);
    action().then(onStatus, (e) => setError(errorMessage(t, e))).finally(() => setBusy(false));
  };
  const changed = slug.trim() && slug.trim() !== status.community;
  return (
    <div className="community-settings">
      <label className="community-field">
        <span>{t("community.name")}</span>
        <div className="community-row">
          <input
            ref={input}
            className="text-input mono"
            value={slug}
            spellCheck={false}
            autoCapitalize="off"
            onChange={(e) => setSlug(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.nativeEvent.isComposing && changed) run(() => api.setCommunity(slug));
            }}
          />
          <button className="btn small" disabled={busy || !changed} onClick={() => run(() => api.setCommunity(slug))}>
            {t("community.save")}
          </button>
        </div>
        <small className="dim">{t("community.nameHint")}</small>
      </label>
      <div className="community-row community-account">
        {status.user ? (
          <>
            <span className="community-signed">{t("community.signedInAs", { name: status.user.displayName || status.user.username })}</span>
            <button className="btn small" disabled={busy} onClick={() => run(api.signOut)}>{t("community.signOut")}</button>
          </>
        ) : (
          <>
            <span className="dim">{t("community.signedOut")}</span>
            <button className="btn small primary" onClick={onSignIn}>{t("community.signIn")}</button>
          </>
        )}
      </div>
      {error && <p className="community-error">{error}</p>}
    </div>
  );
}

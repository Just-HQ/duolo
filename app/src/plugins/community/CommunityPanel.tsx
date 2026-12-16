import { useEffect, useMemo, useRef, useState } from "react";
import { ExternalLink, MessageSquare, Newspaper, Settings, X } from "lucide-react";
import { errorMessage, useT } from "../../i18n";
import type { PluginWindowProps } from "../../ui";
import { communityApi, type Status } from "./api";
import { Chat, forgetAccount, forgetPictures } from "./Chat";
import { Headlines } from "./Headlines";
import { SignIn } from "./SignIn";
import "./community.css";

type Tab = "chat" | "news";
/** The tab shown, kept while Duolo runs. */
let lastTab: Tab = "chat";
/** Who was signed in when the panel last heard (an id, `null` for no one): the pictures downloaded are theirs. */
let account: string | null | undefined;
/** The panels showing, each reading who is signed in again: told when a sign-in, sign-out or community change ends
 *  too late for the panel that asked to show it (it closed, or asked something newer meanwhile), or fails, which
 *  may be after part of it was done (a community is saved before the account is read). */
const panels = new Set<{ current: () => void }>();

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
  /** A sign-in sent and not answered yet, and why the last one failed: kept here, not in the form, which goes
   *  while the headlines show. */
  const [signIn, setSignIn] = useState<{ busy: boolean; error: string | null }>({ busy: false, error: null });
  const [title, setTitle] = useState<string | null>(null);
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);
  /** Answers about who is signed in, in the order asked: an older one that comes after a newer was asked is dropped,
   *  and so is one that comes after the panel closed. */
  const asked = useRef(0);
  const setTab = (next: Tab) => {
    lastTab = next;
    setTabState(next);
  };
  /** The answer, once shown, or its error; `null` when it was dropped. `change`: it answers a change, which still
   *  happened when it is dropped, and maybe in part when it failed: then the panels showing read who is signed in
   *  again. */
  const track = (answer: Promise<Status>, change = false): Promise<Status | null> => {
    const n = ++asked.current;
    const shown = () => alive.current && n === asked.current;
    const reread = () => change && panels.forEach((reload) => reload.current());
    return answer.then(
      (next) => {
        if (!shown()) {
          reread();
          return null;
        }
        if (account !== undefined && account !== (next.user?.id ?? null)) forgetPictures();
        account = next.user?.id ?? null;
        setStatusState(next);
        // Signed in, by this panel's form or not: the form has done its job.
        if (next.user) {
          setSigningIn(false);
          setSignIn({ busy: false, error: null });
        }
        return next;
      },
      (e) => {
        const current = shown();
        reread();
        if (!current) return null;
        throw e;
      },
    );
  };

  const load = () => {
    setError(null);
    track(api.status()).catch((e) => alive.current && setError(errorMessage(t, e)));
  };
  useEffect(load, [api]);
  const reload = useRef(load);
  reload.current = load;
  useEffect(() => {
    panels.add(reload);
    return () => void panels.delete(reload);
  }, []);

  const submitSignIn = (email: string, password: string) => {
    setSignIn({ busy: true, error: null });
    const answer = api.signIn(email, password);
    track(answer, true).catch(() => {});
    // Signed in, the form goes once the panel shows who (`track`); here only why not.
    answer.then(
      (next) => alive.current && !next.user && setSignIn({ busy: false, error: t("community.error.signedOut") }),
      (e) => alive.current && setSignIn({ busy: false, error: errorMessage(t, e) }),
    );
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
          track={track}
          onDone={() => setSettings(false)}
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
        <SignIn
          api={api}
          origin={status.origin}
          busy={signIn.busy}
          error={signIn.error}
          onSubmit={submitSignIn}
          onCancel={() => {
            setSigningIn(false);
            setSignIn({ busy: false, error: null });
          }}
        />
      ) : (
        <Chat
          key={`${status.community}:${status.user?.id ?? ""}`}
          api={api}
          status={status}
          onTitle={setTitle}
          onSignIn={() => setSigningIn(true)}
          onOutdated={load}
        />
      )}
    </div>
  );
}

function CommunitySettings({ status, api, track, onDone, onSignIn }: {
  status: Status;
  api: ReturnType<typeof communityApi>;
  track(answer: Promise<Status>, change?: boolean): Promise<Status | null>;
  onDone(): void;
  onSignIn(): void;
}) {
  const t = useT();
  const user = status.user;
  const [slug, setSlug] = useState(status.community);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const input = useRef<HTMLInputElement>(null);
  // Signing out leaves nothing of what this account wrote.
  const signOut = (id: string) =>
    api.signOut().then((next) => {
      forgetAccount(id);
      return next;
    });
  const run = (action: () => Promise<Status>) => {
    setBusy(true);
    setError(null);
    track(action(), true).then((next) => next && onDone(), (e) => setError(errorMessage(t, e))).finally(() => setBusy(false));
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
        {user ? (
          <>
            <span className="community-signed">{t("community.signedInAs", { name: user.displayName || user.username })}</span>
            <button className="btn small" disabled={busy} onClick={() => run(() => signOut(user.id))}>{t("community.signOut")}</button>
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

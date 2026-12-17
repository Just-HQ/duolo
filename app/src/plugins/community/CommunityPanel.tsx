import { useEffect, useMemo, useRef, useState } from "react";
import { ExternalLink, MessageSquare, Newspaper, Settings, X } from "lucide-react";
import { errorMessage, useT } from "../../i18n";
import { composing } from "../../lib/platform";
import type { PluginWindowProps } from "../../ui";
import { communityApi, type Provider, type Status } from "./api";
import { Chat, forgetAccount, forgetPictures } from "./Chat";
import { Headlines } from "./Headlines";
import { NO_SIGN_IN, SignIn, type SignInState } from "./SignIn";
import "./community.css";

type Tab = "chat" | "news";
/** The tab shown, kept while Duolo runs. */
let lastTab: Tab = "chat";
/** Who was signed in when the panel last heard (an id, `null` for no one): the pictures downloaded are theirs. */
let account: string | null | undefined;
/** How often a panel asks whether the browser came back, while it waits (the plugin answers from memory). */
const BROWSER_LOOK_MS = 1000;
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
  /** Kept here, not in the form, which goes while the headlines show. */
  const [signIn, setSignIn] = useState<SignInState>(NO_SIGN_IN);
  /** The sign-in in the browser this panel waits on; a newer one, or none, ends the wait. */
  const browserFlow = useRef(0);
  const browserTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const [title, setTitle] = useState<string | null>(null);
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
      clearTimeout(browserTimer.current);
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
          setSignIn(NO_SIGN_IN);
          browserFlow.current++;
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
  // A sign-in started in the browser before this panel opened is still waited on.
  useEffect(() => {
    api.browserState().then(
      (s) => {
        if (!alive.current || s.state !== "waiting" || signInBusy.current) return;
        setSigningIn(true);
        waitForBrowser();
      },
      () => {},
    );
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [api]);
  const reload = useRef(load);
  reload.current = load;
  useEffect(() => {
    panels.add(reload);
    return () => void panels.delete(reload);
  }, []);

  const signInBusy = useRef(false);
  signInBusy.current = signIn.busy || signIn.browser;
  /** A code sent before stays usable while a new one is asked for, and when asking fails. */
  const sendCode = (email: string) => {
    setSignIn((s) => ({ ...NO_SIGN_IN, busy: true, sentTo: s.sentTo }));
    api.sendCode(email).then(
      () => alive.current && setSignIn({ ...NO_SIGN_IN, sentTo: email }),
      (e) => alive.current && setSignIn((s) => ({ ...NO_SIGN_IN, sentTo: s.sentTo, error: errorMessage(t, e) })),
    );
  };
  const submitCode = (email: string, code: string) => {
    setSignIn({ ...NO_SIGN_IN, busy: true, sentTo: email });
    const answer = api.signInWithCode(email, code);
    track(answer, true).catch(() => {});
    // Signed in, the form goes once the panel shows who (`track`); here only why not.
    const failed = (error: string) => alive.current && setSignIn({ ...NO_SIGN_IN, sentTo: email, error });
    answer.then((next) => !next.user && failed(t("community.error.signedOut")), (e) => failed(errorMessage(t, e)));
  };
  /** Asks whether the browser came back, until it did, failed, or the wait ends here. */
  const waitForBrowser = () => {
    const flow = ++browserFlow.current;
    setSignIn({ ...NO_SIGN_IN, browser: true });
    const current = () => alive.current && flow === browserFlow.current;
    const look = () => {
      if (!current()) return;
      api.browserState().then(
        (s) => {
          if (!current()) return;
          if (s.state === "waiting") browserTimer.current = setTimeout(look, BROWSER_LOOK_MS);
          else if (s.state === "done") {
            track(api.status(), true).then(
              (next) => next && !next.user && current() && setSignIn({ ...NO_SIGN_IN, error: t("community.error.signedOut") }),
              (e) => current() && setSignIn({ ...NO_SIGN_IN, error: errorMessage(t, e) }),
            );
          } else setSignIn({ ...NO_SIGN_IN, error: s.error ?? null });
        },
        (e) => current() && setSignIn({ ...NO_SIGN_IN, error: errorMessage(t, e) }),
      );
    };
    browserTimer.current = setTimeout(look, BROWSER_LOOK_MS);
  };
  const startBrowser = (provider: Provider) => {
    const flow = ++browserFlow.current;
    setSignIn({ ...NO_SIGN_IN, browser: true });
    const wanted = () => alive.current && flow === browserFlow.current;
    api.browserSignIn(provider)
      .then(({ url, flow: started }) => {
        // Cancelled or replaced while it started: nothing is opened, and the plugin stops waiting for it.
        if (!wanted()) {
          api.cancelSignIn(started).catch(() => {});
          return false;
        }
        return api.open(url).then(
          () => true,
          (e) => {
            // No browser opened: nothing will come back to the port.
            api.cancelSignIn(started).catch(() => {});
            throw e;
          },
        );
      })
      .then(
        (opened) => opened && wanted() && waitForBrowser(),
        (e) => wanted() && setSignIn({ ...NO_SIGN_IN, error: errorMessage(t, e) }),
      );
  };
  const cancelSignIn = () => {
    if (signIn.browser) {
      browserFlow.current++;
      clearTimeout(browserTimer.current);
      setSignIn(NO_SIGN_IN);
      api.cancelSignIn().then(
        // It had signed in before the panel asked: that stays, and the panel shows who.
        (was) => {
          if (was.state === "done") track(api.status(), true).catch(() => {});
        },
        () => {},
      );
      return;
    }
    setSigningIn(false);
    setSignIn(NO_SIGN_IN);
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
          state={signIn}
          email={status.email}
          onBrowser={startBrowser}
          onSendCode={sendCode}
          onCode={submitCode}
          onCancel={cancelSignIn}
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
              if (e.key === "Enter" && !composing(e.nativeEvent) && changed && !busy) run(() => api.setCommunity(slug));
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

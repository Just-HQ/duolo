import { useEffect, useRef, useState } from "react";
import { Github } from "lucide-react";
import { useT } from "../../i18n";
import type { CommunityApi, Provider } from "./api";

/** What the panel keeps of a sign-in (the form goes while the headlines show): a request being answered (`busy`),
 *  a sign-in waiting on the browser, the email a code went to, and why the last try failed. */
export interface SignInState { busy: boolean; browser: boolean; sentTo: string | null; error: string | null }
export const NO_SIGN_IN: SignInState = { busy: false, browser: false, sentTo: null, error: null };

/** Google's "G", in the text color like the other icons. */
function GoogleMark() {
  return (
    <svg width="16" height="16" viewBox="0 0 24 24" aria-hidden="true" fill="currentColor">
      <path d="M12.48 10.92v3.28h7.84c-.24 1.84-.853 3.187-1.787 4.133-1.147 1.147-2.933 2.4-6.053 2.4-4.827 0-8.6-3.893-8.6-8.72s3.773-8.72 8.6-8.72c2.6 0 4.507 1.027 5.907 2.347l2.307-2.307C18.747 1.44 16.133 0 12.48 0 5.867 0 .307 5.387.307 12s5.56 12 12.173 12c3.573 0 6.267-1.173 8.373-3.36 2.16-2.16 2.84-5.213 2.84-7.667 0-.76-.053-1.467-.173-2.053H12.48z" />
    </svg>
  );
}

/** Signing in to ReadmeX: with a code ReadmeX mails, or in the browser with GitHub or Google (those ReadmeX has set
 *  up). `email`: the one to fill in, the last one used. */
export function SignIn({ api, state, email: remembered, onBrowser, onSendCode, onCode, onCancel }: {
  api: CommunityApi;
  state: SignInState;
  email: string | null;
  onBrowser(provider: Provider): void;
  onSendCode(email: string): void;
  onCode(email: string, code: string): void;
  onCancel(): void;
}) {
  const t = useT();
  const [email, setEmail] = useState(state.sentTo ?? remembered ?? "");
  const [code, setCode] = useState("");
  const emailInput = useRef<HTMLInputElement>(null);
  const codeInput = useRef<HTMLInputElement>(null);
  const { busy, browser, sentTo, error } = state;
  /** None until ReadmeX says which it offers; the code works either way. */
  const [providers, setProviders] = useState<Provider[]>([]);
  useEffect(() => {
    let alive = true;
    api.providers().then((list) => alive && setProviders(list), () => {});
    return () => {
      alive = false;
    };
  }, [api]);
  /** The code goes with the email it was sent to; typing another one asks for a new code. */
  const sent = sentTo !== null && sentTo === email.trim();
  useEffect(() => {
    if (sent) codeInput.current?.focus();
    else if (!browser) emailInput.current?.focus();
  }, [sent, browser]);
  // A wrong code is typed again.
  useEffect(() => {
    if (error) setCode("");
  }, [error]);

  const send = () => {
    if (!email.trim() || busy) return;
    setCode("");
    onSendCode(email.trim());
  };
  const typeCode = (value: string) => {
    const digits = value.replace(/\D/g, "").slice(0, 6);
    setCode(digits);
    // Six digits are the whole code: signing in needs no more clicks.
    if (digits.length === 6 && sent && sentTo && !busy) onCode(sentTo, digits);
  };

  if (browser) {
    return (
      <div className="community-signin">
        <h3>{t("community.byReadmex")}</h3>
        <p className="dim">{t("community.inBrowser")}</p>
        <div className="community-row">
          <button type="button" className="btn" onClick={onCancel}>{t("common.cancel")}</button>
        </div>
      </div>
    );
  }
  return (
    <div className="community-signin">
      <h3>{t("community.byReadmex")}</h3>
      <form
        className="community-row"
        onSubmit={(e) => {
          e.preventDefault();
          send();
        }}
      >
        <input
          ref={emailInput}
          className="text-input"
          type="email"
          autoComplete="email"
          placeholder={t("community.email")}
          value={email}
          onChange={(e) => setEmail(e.target.value)}
        />
        <button type="submit" className={`btn ${sent ? "" : "primary"}`} disabled={busy || !email.trim()}>
          {sent ? t("community.resend") : t("community.sendCode")}
        </button>
      </form>
      {sent && (
        <>
          <p className="dim">{t("community.codeSent", { email: sentTo })}</p>
          <input
            ref={codeInput}
            className="text-input community-code"
            inputMode="numeric"
            autoComplete="one-time-code"
            placeholder={t("community.code")}
            value={code}
            disabled={busy}
            onChange={(e) => typeCode(e.target.value)}
          />
        </>
      )}
      {busy && sent && code.length === 6 && <p className="dim">{t("community.signingIn")}</p>}
      {error && <p className="community-error">{error}</p>}
      {providers.length > 0 && (
        <>
          <div className="community-or dim">{t("community.or")}</div>
          <div className="community-providers">
            {providers.map((p) => {
              const name = p === "github" ? "GitHub" : "Google";
              return (
                <button
                  key={p}
                  type="button"
                  className="icon-btn"
                  disabled={busy}
                  title={t("community.signInWith", { provider: name })}
                  aria-label={t("community.signInWith", { provider: name })}
                  onClick={() => onBrowser(p)}
                >
                  {p === "github" ? <Github size={18} strokeWidth={1.75} /> : <GoogleMark />}
                </button>
              );
            })}
          </div>
        </>
      )}
      <div className="community-row">
        {/* Once asked, ReadmeX signs in whether or not the answer is still wanted: wait for it. */}
        <button type="button" className="btn" disabled={busy} onClick={onCancel}>{t("common.cancel")}</button>
      </div>
    </div>
  );
}

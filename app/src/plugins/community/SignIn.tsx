import { useEffect, useRef, useState } from "react";
import { Github } from "lucide-react";
import { useT } from "../../i18n";
import type { CommunityApi, Provider } from "./api";

/** What the panel keeps of a sign-in (the form goes while the headlines show): a request being answered (`busy`),
 *  a sign-in waiting on the browser, the email a code went to, and why the last try failed. */
export interface SignInState { busy: boolean; browser: boolean; sentTo: string | null; error: string | null }
export const NO_SIGN_IN: SignInState = { busy: false, browser: false, sentTo: null, error: null };

/** Signing in to ReadmeX: in the browser with GitHub or Google (those ReadmeX has set up), or with a code ReadmeX
 *  mails. `email`: the one to fill in, the last one used. */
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
      {providers.length > 0 && (
        <>
          <div className="community-providers">
            {providers.map((p) => (
              <button key={p} type="button" className="btn" disabled={busy} onClick={() => onBrowser(p)}>
                {p === "github" && <Github size={14} strokeWidth={1.75} />}
                {p === "github" ? "GitHub" : "Google"}
              </button>
            ))}
          </div>
          <div className="community-or dim">{t("community.or")}</div>
        </>
      )}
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
      <div className="community-row">
        {/* Once asked, ReadmeX signs in whether or not the answer is still wanted: wait for it. */}
        <button type="button" className="btn" disabled={busy} onClick={onCancel}>{t("common.cancel")}</button>
      </div>
    </div>
  );
}

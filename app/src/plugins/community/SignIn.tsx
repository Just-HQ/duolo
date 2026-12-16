import { useEffect, useRef, useState } from "react";
import { useT } from "../../i18n";
import type { CommunityApi } from "./api";

/** Signing in with a ReadmeX account's email and password (ReadmeX's in-app email sign-in). Accounts made with
 *  GitHub or Google, and new ones, are sent to ReadmeX's site. The panel sends it (`onSubmit`) and keeps whether
 *  it is being answered (`busy`). */
export function SignIn({ api, origin, busy, error, onSubmit, onCancel }: {
  api: CommunityApi;
  origin: string;
  busy: boolean;
  error: string | null;
  onSubmit(email: string, password: string): void;
  onCancel(): void;
}) {
  const t = useT();
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const first = useRef<HTMLInputElement>(null);
  useEffect(() => first.current?.focus(), []);

  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!email.trim() || !password || busy) return;
    onSubmit(email.trim(), password);
  };

  return (
    <form className="community-signin" onSubmit={submit}>
      <h3>{t("community.signInTitle")}</h3>
      <p className="dim">{t("community.signInWhy")}</p>
      <input
        ref={first}
        className="text-input"
        type="email"
        autoComplete="email"
        placeholder={t("community.email")}
        value={email}
        onChange={(e) => setEmail(e.target.value)}
      />
      <input
        className="text-input"
        type="password"
        autoComplete="current-password"
        placeholder={t("community.password")}
        value={password}
        onChange={(e) => setPassword(e.target.value)}
      />
      {error && <p className="community-error">{error}</p>}
      <div className="community-row">
        <button type="submit" className="btn primary" disabled={busy || !email.trim() || !password}>
          {busy ? t("community.signingIn") : t("community.signIn")}
        </button>
        {/* Once asked, ReadmeX signs in whether or not the answer is still wanted: wait for it. */}
        <button type="button" className="btn" disabled={busy} onClick={onCancel}>{t("common.cancel")}</button>
      </div>
      <p className="community-note dim">
        {t("community.noPassword")}{" "}
        <button type="button" className="community-link" onClick={() => void api.open(`${origin}/settings`).catch(() => {})}>
          {t("community.openSettings")}
        </button>
        {" · "}
        <button type="button" className="community-link" onClick={() => void api.open(origin).catch(() => {})}>
          {t("community.signUp")}
        </button>
      </p>
    </form>
  );
}

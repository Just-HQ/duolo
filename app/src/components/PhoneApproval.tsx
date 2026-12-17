import { useRef, useState } from "react";
import { useT } from "../i18n";
import { api } from "../lib/api";
import { useModalFocus } from "../lib/modal";
import { usePhones } from "../lib/phones";

export function PhoneApproval({ onError }: { onError(err: unknown): void }) {
  // Share the existing sidebar and pairing poller, with no extra timer.
  const { pending, refresh } = usePhones(Infinity);
  if (!pending?.approval) return null;
  const request = pending.approval;
  const decide = async (allow: boolean) => {
    try {
      await api.linkDecidePairing(request, allow);
    } catch (err) {
      onError(err);
    } finally {
      refresh();
    }
  };
  return <Decision key={request} name={pending.name} decide={decide} />;
}

function Decision({ name, decide }: { name: string; decide(allow: boolean): Promise<void> }) {
  const t = useT();
  const reject = useRef<HTMLButtonElement>(null);
  const [busy, setBusy] = useState(false);
  useModalFocus(reject);
  const choose = (allow: boolean) => {
    if (busy) return;
    setBusy(true);
    void decide(allow).finally(() => setBusy(false));
  };
  return (
    <div className="scrim" onKeyDown={(e) => {
      e.stopPropagation();
      if (e.key === "Escape") choose(false);
    }}>
      <div className="dialog" role="alertdialog" aria-modal="true" aria-labelledby="approve-phone">
        <h2 id="approve-phone">{t("phone.pair")}</h2>
        <p>{t("phone.approval", { name })}</p>
        <div className="dialog-actions">
          <button className="btn" ref={reject} disabled={busy} onClick={() => choose(false)}>{t("phone.reject")}</button>
          <button className="btn primary" disabled={busy} onClick={() => choose(true)}>{t("phone.allow")}</button>
        </div>
      </div>
    </div>
  );
}

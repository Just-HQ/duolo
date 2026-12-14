import { useT } from "../../i18n";
import { targetAddress, type DatabaseAccess, type DatabaseConnection, type DatabaseActivity } from "./api";

export function ApprovalCard({
  pending,
  target,
  busy,
  resolve,
}: {
  pending: NonNullable<DatabaseActivity["pending"]>;
  target: [DatabaseConnection, DatabaseAccess];
  busy: boolean;
  resolve(decision: "read" | "once" | "deny"): void;
}) {
  const t = useT();
  return (
    <section className="db-approval selectable">
      <strong>
        {t(pending.connection ? "db.ask" : "db.tabAccess")} · {target[0].name} · {target[0].target.kind}
      </strong>
      <p>{targetAddress(target[0].target)}</p>
      {pending.reason && <p>{pending.reason}</p>}
      {pending.operation && (
        <pre>
          {pending.operation.sql}
          {"\n"}
          {pending.operation.paramsText}
        </pre>
      )}
      <div className="db-actions">
        {pending.operation && (
          <button className="btn small" disabled={busy} onClick={() => resolve("once")}>
            {t(pending.connection ? "db.executeWrite" : "db.once")}
          </button>
        )}
        {!pending.connection && !target[1] && (
          <button className="btn small" disabled={busy} onClick={() => resolve("read")}>
            {t("db.grantTask")}
          </button>
        )}
        <button className="btn small" disabled={busy} onClick={() => resolve("deny")}>
          {t("chat.deny")}
        </button>
      </div>
    </section>
  );
}

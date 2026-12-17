import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type MutableRefObject } from "react";
import { createPortal } from "react-dom";
import { Check, ChevronRight, Copy, Database, Eye, EyeOff, FileSearch, Link2, Pencil, Play, Plus, Search, SquarePen, TriangleAlert, X } from "lucide-react";
import { open } from "@tauri-apps/plugin-dialog";
import { errorMessage, useI18n, useT } from "../../i18n";
import type { Project } from "../../lib/api";
import "./database.css";
import {
  databaseApi,
  targetAddress,
  type DatabaseApi,
  type DatabaseAccess,
  type DatabaseCheck,
  type DatabaseConnection,
  type DatabaseDriver,
  type DatabaseFound,
  type DatabaseGrant,
  type DatabaseRecord,
  type DatabaseResult,
  type DatabaseTarget,
} from "./api";
import { useModalFocus } from "../../lib/modal";
import { composing, kbd, matches } from "../../lib/platform";
import type { PanelContext } from "../../ui";

/** The plugin's commands, called as the plugin drawing this window. */
export const Db = createContext<DatabaseApi | null>(null);

function useDatabase(): DatabaseApi {
  const db = useContext(Db);
  if (!db) throw new Error("the database window draws its parts");
  return db;
}

/** How long ago, in the user's language: "3 minutes ago". */
function ago(at: number, locale: string) {
  const s = Math.max(0, Date.now() / 1000 - at);
  const format = new Intl.RelativeTimeFormat(locale, { numeric: "auto" });
  if (s < 60) return format.format(0, "second");
  if (s < 3600) return format.format(-Math.floor(s / 60), "minute");
  if (s < 86400) return format.format(-Math.floor(s / 3600), "hour");
  return format.format(-Math.floor(s / 86400), "day");
}

/** What Esc undoes before it closes the window (a pending deletion, an open list). */
type Back = MutableRefObject<(() => void) | null>;

/** A project's database window: connections on the left; on the right one connection (query with its tables,
 *  agent access, history), or the form to add or edit one. Opened from a task (`initialTask`), it starts on
 *  access with that task first. Each connection keeps its SQL, results and tables while the window is open. */
export function DatabaseDialog({
  ctx,
  project,
  initialTask,
  onDone,
}: {
  ctx: PanelContext;
  project: Project;
  initialTask: number | null;
  onDone(): void;
}) {
  const t = useT();
  const db = useMemo(() => databaseApi(ctx), [ctx]);
  const close = useRef<HTMLButtonElement>(null);
  useModalFocus(close);
  const [drivers, setDrivers] = useState<DatabaseDriver[]>([]);
  const [entries, setEntries] = useState<DatabaseConnection[] | null>(null);
  const [selected, setSelected] = useState("");
  /** Connections looked at in this window: they stay mounted (hidden) so nothing typed is lost. */
  const [opened, setOpened] = useState<string[]>([]);
  const [revision, refresh] = useState(0);
  const [mode, setMode] = useState<"view" | "add" | "edit">("view");
  const [error, setError] = useState("");
  const back = useRef<(() => void) | null>(null);
  useEffect(() => {
    let live = true;
    db.list(project.id, null).then(
      (list) => {
        if (!live) return;
        const connections = list.map(([c]) => c);
        setEntries(connections);
        setSelected((id) => (connections.some((c) => c.id === id) ? id : (connections[0]?.id ?? "")));
      },
      (e) => live && setError(errorMessage(t, e)),
    );
    return () => {
      live = false;
    };
  }, [project.id, revision, t]);
  useEffect(() => {
    if (selected) setOpened((ids) => (ids.includes(selected) ? ids : [...ids, selected]));
  }, [selected]);
  const canGoBack = mode !== "view" && !!entries?.length;
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      // Esc while composing with an input method only ends the composition.
      if (e.key !== "Escape" || composing(e)) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      if (back.current) back.current();
      else if (canGoBack) setMode("view");
      else onDone();
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [onDone, canGoBack]);
  useEffect(() => {
    let live = true;
    db.drivers().then(
      (value) => live && setDrivers(value),
      (e) => live && setError(errorMessage(t, e)),
    );
    return () => {
      live = false;
    };
  }, [t]);
  const entry = entries?.find((c) => c.id === selected);
  const driverName = (c: DatabaseConnection) => drivers.find((d) => d.kind === c.target.kind)?.name ?? c.target.kind;
  const form = mode !== "view" || !entry;
  const changed = () => {
    refresh((v) => v + 1);
    window.dispatchEvent(new CustomEvent("duolo:connections-changed", { detail: project.id }));
  };
  return createPortal(
    <Db.Provider value={db}>
      <div className="scrim">
        <section role="dialog" aria-modal="true" aria-labelledby="database-title" className="dialog db-dialog">
          <header>
            <Database size={16} strokeWidth={1.75} />
            <h2 id="database-title">{t("db.title")}</h2>
            <span className="db-project">{project.name}</span>
            <button className="icon-btn" ref={close} onClick={onDone} aria-label={t("common.collapse")} title={t("common.collapse")}>
              <X size={16} />
            </button>
          </header>
          <div className="db-layout">
            <nav aria-label={t("db.connections")}>
              <div className="db-nav-title">{t("db.connections")}</div>
              {entries?.map((c) => (
                <button
                  key={c.id}
                  className={`db-conn${mode !== "add" && selected === c.id ? " selected" : ""}`}
                  onClick={() => {
                    setMode("view");
                    setSelected(c.id);
                  }}
                >
                  <span
                    className={`db-dot${c.ok === true ? " is-ok" : c.ok === false ? " is-bad" : ""}`}
                    title={c.ok === true ? t("db.statusOk") : c.ok === false ? t("db.statusFailed") : undefined}
                  />
                  <span className="db-conn-text">
                    <strong className="ellipsis">{c.name}</strong>
                    <small className="ellipsis">
                      {driverName(c)} ·{" "}
                      {t(c.default_access === "write" ? "db.tasksWrite" : c.default_access === "ask" ? "db.ask" : c.default_access === "read" ? "db.tasksRead" : "db.tasksNone")}
                    </small>
                  </span>
                </button>
              ))}
              <button className={`db-conn db-new${mode === "add" || entries?.length === 0 ? " selected" : ""}`} onClick={() => setMode("add")}>
                <Plus size={14} />
                {t("db.add")}
              </button>
            </nav>
            <main>
              {error && (
                <p role="alert" className="db-error db-main-error">
                  {error}
                </p>
              )}
              {!entries || !drivers.length
                ? !error && <small className="db-hint db-wait">{t("common.pleaseWait")}</small>
                : form && (
                    <Connect
                      drivers={drivers}
                      key={mode === "edit" && entry ? entry.id : project.id}
                      project={project}
                      editing={mode === "edit" ? (entry ?? null) : null}
                      back={back}
                      onCancel={entries.length > 0 ? () => setMode("view") : null}
                      onSaved={(id) => {
                        setSelected(id);
                        setMode("view");
                        changed();
                      }}
                      onRemoved={() => {
                        setMode("view");
                        changed();
                      }}
                    />
                  )}
              {entries &&
                drivers.length > 0 &&
                opened.map((id) => {
                  const c = entries.find((x) => x.id === id);
                  return (
                    c && (
                      <Workbench
                        key={c.id}
                        active={!form && c.id === selected}
                        back={back}
                        project={project}
                        connection={c}
                        driver={driverName(c)}
                        revision={revision}
                        initialTask={initialTask}
                        onEdit={() => setMode("edit")}
                        onChanged={changed}
                      />
                    )
                  );
                })}
            </main>
          </div>
        </section>
      </div>
    </Db.Provider>,
    document.body,
  );
}

type Kind = DatabaseDriver["kind"];

/** 连接表单里的各项；从连接地址拆出来的也是这些。 */
interface Fields {
  kind: Kind;
  host: string;
  port: string;
  database: string;
  user: string;
  password: string;
  path: string;
  tls: boolean;
}

const SCHEMES: Record<string, Kind> = {
  postgres: "postgres",
  postgresql: "postgres",
  mysql: "mysql",
  mariadb: "mariadb",
  sqlite: "sqlite",
};

const isLocal = (host: string) => ["localhost", "127.0.0.1", "::1", "[::1]", ""].includes(host.trim().toLowerCase());

/** 把 `postgres://用户:密码@主机:端口/库名?sslmode=disable` 这样的地址拆成表单的各项；认不出时为 null。SQLite 的相对路径按项目目录算。 */
export function parseDatabaseUrl(text: string, root: string, drivers: DatabaseDriver[]): Partial<Fields> | null {
  const url = text.trim();
  const scheme = /^([a-z]+):/i.exec(url)?.[1]?.toLowerCase();
  const kind = scheme ? SCHEMES[scheme] : undefined;
  if (!kind) return null;
  if (kind === "sqlite") {
    let path = decodeURIComponent(url.replace(/^sqlite:(\/\/)?/i, "").replace(/\?.*$/, ""));
    if (!path) return null;
    if (!/^([/\\]|[a-z]:)/i.test(path)) path = `${root.replace(/[/\\]$/, "")}/${path.replace(/^\.[/\\]/, "")}`;
    return { kind, path };
  }
  let parsed: URL;
  try {
    parsed = new URL(url);
  } catch {
    return null;
  }
  const host = parsed.hostname.replace(/^\[(.*)\]$/, "$1");
  if (!host) return null;
  const query = parsed.searchParams;
  const ssl = (query.get("sslmode") ?? query.get("ssl-mode") ?? query.get("ssl") ?? "").toLowerCase();
  const tls = ["disable", "disabled", "false", "0", "off"].includes(ssl) ? false : ssl ? true : !isLocal(host);
  return {
    kind,
    host,
    port: parsed.port || String(drivers.find((d) => d.kind === kind)?.defaultPort ?? ""),
    database: decodeURIComponent(parsed.pathname.replace(/^\//, "")),
    user: decodeURIComponent(parsed.username),
    password: decodeURIComponent(parsed.password),
    tls,
  };
}

/** 去掉地址里的密码再显示。 */
const withoutPassword = (url: string) => url.replace(/(\/\/[^:/@]+):[^@]*@/, "$1:••••@");

/** The form's fields for a saved connection (its password stays saved, not shown). */
function fieldsOf(target: DatabaseTarget, drivers: DatabaseDriver[]): Fields {
  if (target.kind === "sqlite") {
    return { kind: "sqlite", host: "localhost", port: "", database: "", user: "", password: "", path: target.path, tls: false };
  }
  const port = String(target.port || drivers.find((d) => d.kind === target.kind)?.defaultPort || "");
  return { ...target, port, password: "", path: "" };
}

/** Adding a connection, or editing a saved one (`editing`): test it, save it, or delete it. */
function Connect({
  project,
  drivers,
  editing,
  back,
  onSaved,
  onCancel,
  onRemoved,
}: {
  project: Project;
  drivers: DatabaseDriver[];
  editing: DatabaseConnection | null;
  back: Back;
  onSaved(id: string): void;
  /** 已经有连接时可以取消，回到之前看的连接。 */
  onCancel: (() => void) | null;
  onRemoved(): void;
}) {
  const db = useDatabase();
  const t = useT();
  const [fields, setFields] = useState<Fields>(() =>
    editing
      ? fieldsOf(editing.target, drivers)
      : {
          kind: drivers[0].kind,
          host: "localhost",
          port: String(drivers[0].defaultPort ?? ""),
          database: "",
          user: "",
          password: "",
          path: "",
          tls: false,
        },
  );
  /** 自己动过 TLS 开关后，改主机不再自动切换。 */
  const [tlsTouched, setTlsTouched] = useState(!!editing);
  const [name, setName] = useState(editing?.name ?? "");
  const [url, setUrl] = useState("");
  const [urlBad, setUrlBad] = useState(false);
  const [found, setFound] = useState<DatabaseFound[]>([]);
  const [picked, setPicked] = useState("");
  const [showPassword, setShowPassword] = useState(false);
  const [busy, setBusy] = useState<"test" | "save" | null>(null);
  const [checked, setChecked] = useState<DatabaseCheck | null>(null);
  const [removing, setRemoving] = useState(false);
  const [error, setError] = useState("");
  const first = useRef<HTMLInputElement>(null);
  const sqlite = fields.kind === "sqlite";
  const driverName = drivers.find((d) => d.kind === fields.kind)?.name ?? fields.kind;
  /** A change makes an earlier test result stale. */
  const set = (patch: Partial<Fields>) => {
    setFields((f) => ({ ...f, ...patch }));
    setChecked(null);
    setError("");
  };

  useEffect(() => {
    first.current?.focus();
    if (editing) return;
    let live = true;
    db.detect(project.root).then(
      (list) => live && setFound(list),
      () => {}, // 找不到就不列，照样手填。
    );
    return () => {
      live = false;
    };
  }, [project.root]);
  useEffect(() => {
    back.current = removing ? () => setRemoving(false) : null;
    return () => {
      back.current = null;
    };
  }, [removing, back]);

  const fill = (text: string) => {
    const parsed = parseDatabaseUrl(text, project.root, drivers);
    setUrlBad(!!text.trim() && !parsed);
    if (!parsed) return;
    set(parsed);
    setTlsTouched(false);
  };
  const chooseKind = (kind: Kind) => {
    const driver = drivers.find((d) => d.kind === kind);
    if (!driver || kind === fields.kind) return;
    set({ kind, port: String(driver.defaultPort ?? "") });
  };
  const pick = async () => {
    try {
      const file = await open({
        directory: false,
        multiple: false,
        defaultPath: project.root,
        filters: [{ name: t("db.file"), extensions: ["db", "sqlite", "sqlite3", "db3"] }, { name: "*", extensions: ["*"] }],
      });
      if (file) set({ path: file });
    } catch (e) {
      setError(errorMessage(t, e));
    }
  };
  /** 名字空着时用的：库名或文件名，和后端一样。 */
  const autoName = sqlite
    ? (fields.path.split(/[/\\]/).pop() ?? "").replace(/\.[^.]+$/, "")
    : fields.database || fields.host;
  const target = (): DatabaseTarget =>
    sqlite
      ? { kind: "sqlite", path: fields.path.trim() }
      : {
          kind: fields.kind as Exclude<Kind, "sqlite">,
          host: fields.host.trim(),
          port: Number(fields.port),
          database: fields.database.trim(),
          user: fields.user.trim(),
          tls: fields.tls,
        };
  const password = sqlite ? "" : fields.password;
  const work = async (kind: "test" | "save") => {
    setBusy(kind);
    setError("");
    try {
      if (kind === "test") setChecked(await db.test(project.id, editing?.id ?? null, target(), password));
      else if (editing) onSaved(await db.update(project.id, editing.id, name.trim(), target(), password));
      else onSaved(await db.add(project.id, name.trim(), target(), password));
    } catch (err) {
      setChecked(null);
      setError(errorMessage(t, err));
    } finally {
      setBusy(null);
    }
  };

  return (
    <form
      className="db-form"
      onSubmit={(e) => {
        e.preventDefault();
        void work("save");
      }}
    >
      <div className="db-form-body">
        <h3>{editing ? t("db.editTitle", { name: editing.name }) : t("db.add")}</h3>

        {!editing && (
          <section className="db-field">
            {found.length > 0 && (
              <>
                <span className="db-label">{t("db.found")}</span>
                <div className="db-found" role="radiogroup" aria-label={t("db.found")}>
                  {found.map((f) => (
                    <button
                      type="button"
                      role="radio"
                      aria-checked={picked === f.url}
                      key={f.url}
                      className={`db-found-item${picked === f.url ? " is-on" : ""}`}
                      onClick={() => {
                        setPicked(f.url);
                        setUrl("");
                        fill(f.url);
                      }}
                    >
                      <span className="db-radio" />
                      <span className="db-found-text">
                        <span>
                          <code>{f.key}</code>
                          <small>{f.file}</small>
                        </span>
                        <small className="ellipsis mono">{withoutPassword(f.url)}</small>
                      </span>
                    </button>
                  ))}
                </div>
              </>
            )}
            <label className="db-url">
              <Link2 size={13} strokeWidth={1.75} />
              <input
                ref={first}
                className="mono"
                value={url}
                spellCheck={false}
                aria-label={t("db.urlPaste")}
                placeholder={t("db.urlPaste")}
                onChange={(e) => {
                  setUrl(e.target.value);
                  setPicked("");
                  fill(e.target.value);
                }}
              />
            </label>
            {urlBad && <span className="db-hint is-bad">{t("db.urlInvalid")}</span>}
          </section>
        )}

        <section className="db-field db-fields">
          {!editing && <span className="db-label">{t("db.fieldsHint")}</span>}
          <div className="db-kinds" role="radiogroup" aria-label={t("db.driver")}>
            {drivers.map((driver) => (
              <button
                type="button"
                role="radio"
                aria-checked={fields.kind === driver.kind}
                key={driver.kind}
                className={fields.kind === driver.kind ? "is-on" : ""}
                onClick={() => chooseKind(driver.kind)}
              >
                {driver.name}
              </button>
            ))}
          </div>

          {sqlite ? (
            <label className="db-field">
              <span className="db-label">{t("db.file")}</span>
              <span className="db-row">
                <input
                  required
                  ref={editing ? first : undefined}
                  className="text-input mono grow"
                  value={fields.path}
                  spellCheck={false}
                  placeholder={`${project.root}/data.db`}
                  onChange={(e) => set({ path: e.target.value })}
                />
                <button type="button" className="btn" onClick={pick}>
                  <FileSearch size={14} />
                  {t("db.pickFile")}
                </button>
              </span>
            </label>
          ) : (
            <>
              <div className="db-grid2 db-host-row">
                <label className="db-field">
                  <span className="db-label">{t("db.host")}</span>
                  <input
                    required
                    ref={editing ? first : undefined}
                    className="text-input"
                    value={fields.host}
                    spellCheck={false}
                    onChange={(e) => {
                      const host = e.target.value;
                      set(tlsTouched ? { host } : { host, tls: !isLocal(host) });
                    }}
                  />
                </label>
                <label className="db-field">
                  <span className="db-label">{t("db.port")}</span>
                  <input
                    required
                    className="text-input"
                    inputMode="numeric"
                    pattern="[0-9]{1,5}"
                    value={fields.port}
                    onChange={(e) => set({ port: e.target.value.replace(/\D/g, "") })}
                  />
                </label>
              </div>
              <div className="db-grid2">
                <label className="db-field">
                  <span className="db-label">{t("db.database")}</span>
                  <input required className="text-input" value={fields.database} spellCheck={false} onChange={(e) => set({ database: e.target.value })} />
                </label>
                <label className="db-field">
                  <span className="db-label">{t("db.user")}</span>
                  <input
                    required
                    className="text-input"
                    value={fields.user}
                    spellCheck={false}
                    autoComplete="off"
                    onChange={(e) => set({ user: e.target.value })}
                  />
                </label>
              </div>
              <label className="db-field">
                <span className="db-label">{t("db.password")}</span>
                <span className="db-password">
                  <input
                    type={showPassword ? "text" : "password"}
                    autoComplete="new-password"
                    value={fields.password}
                    placeholder={editing ? t("db.passwordKeep") : undefined}
                    onChange={(e) => set({ password: e.target.value })}
                  />
                  <button
                    type="button"
                    className="icon-btn"
                    title={t(showPassword ? "db.hidePassword" : "db.showPassword")}
                    aria-label={t(showPassword ? "db.hidePassword" : "db.showPassword")}
                    onClick={() => setShowPassword(!showPassword)}
                  >
                    {showPassword ? <EyeOff size={14} /> : <Eye size={14} />}
                  </button>
                </span>
                <span className="db-hint">{t(editing ? "db.passwordKeepHint" : "db.passwordHint")}</span>
              </label>
            </>
          )}

          {editing && Object.entries(target()).some(([key, v]) => v !== Reflect.get(editing.target, key)) && (
            <p className="db-warn">{t("db.retarget")}</p>
          )}
          <div className="db-grid2 db-name-row">
            <label className="db-field">
              <span className="db-label">{t("db.name")}</span>
              <input className="text-input" value={name} placeholder={autoName} onChange={(e) => setName(e.target.value)} />
            </label>
            {!sqlite && (
              <label className="db-tls">
                <input
                  type="checkbox"
                  className="switch"
                  checked={fields.tls}
                  onChange={(e) => {
                    setTlsTouched(true);
                    set({ tls: e.target.checked });
                  }}
                />
                <span>
                  {t("db.tls")}
                  <small> · {t("db.tlsLocal")}</small>
                </span>
              </label>
            )}
          </div>

          {error && (
            <p role="alert" className="db-error">
              {error}
            </p>
          )}
        </section>
      </div>

      <footer className="db-form-foot">
        {editing &&
          (removing ? (
            <span className="db-remove">
              <span>{t("db.removeNote")}</span>
              <button type="button" className="btn small" onClick={() => setRemoving(false)}>
                {t("common.cancel")}
              </button>
              <button
                type="button"
                className="btn small primary danger"
                onClick={() => void db.remove(project.id, editing.id).then(onRemoved, (e) => setError(errorMessage(t, e)))}
              >
                {t("project.removeAction")}
              </button>
            </span>
          ) : (
            <button type="button" className="link-btn db-danger-link" onClick={() => setRemoving(true)}>
              {t("db.removeConnection")}
            </button>
          ))}
        {!removing && busy && <small className="db-hint">{t("db.connecting")}</small>}
        {!removing && !busy && checked && (
          <small className="db-checked" role="status">
            <Check size={13} strokeWidth={2.4} />
            {t("db.tested", { driver: driverName, version: checked.version, ms: checked.elapsedMs, count: checked.truncated ? checked.tables + "+" : checked.tables })}
          </small>
        )}
        <span className="grow" />
        {onCancel && (
          <button type="button" className="btn" onClick={onCancel}>
            {t("common.cancel")}
          </button>
        )}
        <button
          type="button"
          className="btn"
          disabled={!!busy}
          onClick={(e) => {
            // The browser's own check of the required fields, as for saving.
            if (e.currentTarget.form?.reportValidity()) void work("test");
          }}
        >
          {t("db.test")}
        </button>
        <button type="submit" className="btn primary" disabled={!!busy}>
          {editing ? t("db.save") : t("db.connect")}
        </button>
      </footer>
    </form>
  );
}

type Tab = "query" | "access" | "history";

/** One connection: name and address, then query (with its tables), agent access and history. Stays mounted
 *  while the window is open, hidden when another connection is shown. */
function Workbench({
  active,
  back,
  project,
  connection: c,
  driver,
  revision,
  initialTask,
  onEdit,
  onChanged,
}: {
  active: boolean;
  back: Back;
  project: Project;
  connection: DatabaseConnection;
  driver: string;
  revision: number;
  initialTask: number | null;
  onEdit(): void;
  onChanged(): void;
}) {
  const db = useDatabase();
  const t = useT();
  const [tab, setTab] = useState<Tab>(initialTask !== null ? "access" : "query");
  const [sql, setSql] = useState("");
  const [grants, setGrants] = useState<DatabaseGrant[] | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    if (!active) return;
    let live = true;
    db.grants(project.id, c.id).then(
      (list) => live && setGrants(list),
      (e) => live && setError(errorMessage(t, e)),
    );
    return () => {
      live = false;
    };
  }, [active, project.id, c.id, revision, t]);
  const address = targetAddress(c.target);
  const allowed = grants?.filter((g) => g.access !== null).length ?? 0;
  const tabs: [Tab, string, string | null][] = [
    ["query", t("db.tabQuery"), null],
    ["access", t("db.tabAccess"), grants ? t("db.tabAccessCount", { count: allowed }) : null],
    ["history", t("db.history"), null],
  ];
  return (
    <div className="db-work" hidden={!active}>
      <div className="db-head">
        <div className="grow">
          <h3 className="ellipsis">{c.name}</h3>
          <small className="db-address selectable" title={address}>
            {driver} · {address}
            {c.target.kind !== "sqlite" && c.target.tls && " · TLS"}
          </small>
        </div>
        <button className="icon-btn" title={t("db.edit")} aria-label={t("db.edit")} onClick={onEdit}>
          <Pencil size={14} strokeWidth={1.75} />
        </button>
      </div>
      <div className="db-tabs" role="tablist">
        {tabs.map(([id, label, count]) => (
          <button key={id} role="tab" aria-selected={tab === id} className={tab === id ? "is-on" : ""} onClick={() => setTab(id)}>
            {label}
            {count && <small>{count}</small>}
          </button>
        ))}
      </div>
      {error && (
        <p role="alert" className="db-error db-main-error">
          {error}
        </p>
      )}
      <QueryPane project={project.id} connection={c} active={active && tab === "query"} sql={sql} setSql={setSql} />
      {active && tab === "access" && (
        <Access
          project={project}
          connection={c}
          grants={grants}
          first={initialTask}
          back={back}
          onChanged={() => {
            setError("");
            onChanged();
          }}
          onError={(e) => setError(errorMessage(t, e))}
        />
      )}
      {active && tab === "history" && (
        <HistoryList
          project={project.id}
          connection={c.id}
          onPick={(text) => {
            setSql(text);
            setTab("query");
          }}
        />
      )}
    </div>
  );
}

/** Agent access levels and their descriptions. */
export const LEVELS: [DatabaseAccess, "db.noAccess" | "db.read" | "db.ask" | "db.write", "db.noneHint" | "db.readHint" | "db.askHint" | "db.writeHint"][] = [
  [null, "db.noAccess", "db.noneHint"],
  ["read", "db.read", "db.readHint"],
  ["ask", "db.ask", "db.askHint"],
  ["write", "db.write", "db.writeHint"],
];

/** Override the project default for one task. */
function AccessPicker({ value, onChange, label }: { value: DatabaseAccess; onChange(a: DatabaseAccess): void; label: string }) {
  const t = useT();
  return (
    <span className="db-access" role="radiogroup" aria-label={label}>
      {LEVELS.map(([access, text]) => (
        <button
          key={text}
          role="radio"
          aria-checked={value === access}
          className={value === access ? `is-on${access === "write" ? " is-write" : ""}` : ""}
          onClick={() => value !== access && onChange(access)}
        >
          {t(text)}
        </button>
      ))}
    </span>
  );
}

/** Agent access: the project's default, then only the tasks set on their own (and the task the window was
 *  opened from); the others fold into one line. */
function Access({
  project,
  connection: c,
  grants,
  first,
  back,
  onChanged,
  onError,
}: {
  project: Project;
  connection: DatabaseConnection;
  grants: DatabaseGrant[] | null;
  first: number | null;
  back: Back;
  onChanged(): void;
  onError(e: unknown): void;
}) {
  const db = useDatabase();
  const { t, locale } = useI18n();
  const [restOpen, setRestOpen] = useState(false);
  useEffect(() => {
    back.current = restOpen ? () => setRestOpen(false) : null;
    return () => {
      back.current = null;
    };
  }, [restOpen, back]);
  const change = (work: Promise<void>) => void work.then(onChanged, onError);
  const fallback = c.default_access ?? null;
  const grantOf = (task: number) => grants?.find((g) => g.task === task);
  // The task the window was opened from first, the others in the sidebar's order.
  const own = project.tasks
    .filter((task) => task.id === first || grantOf(task.id)?.overridden)
    .sort((a, b) => Number(b.id === first) - Number(a.id === first));
  const rest = project.tasks.filter((task) => !own.includes(task));
  const title = (task: Project["tasks"][number]) => (task.untitled ? t("task.untitled") : task.title);
  const levelName = (a: DatabaseAccess) => t(LEVELS.find(([x]) => x === a)![1]);
  return (
    <div className="db-pane db-access-pane">
      <p className="db-note">{t("db.aiNote")}</p>
      <section className="db-section">
        <h4>{t("db.defaultAccess")}</h4>
        <div className="db-card db-default">
          <div className="db-levels" role="radiogroup" aria-label={t("db.defaultAccess")}>
            {LEVELS.map(([access, name, hint]) => (
              <button
                key={name}
                role="radio"
                aria-checked={fallback === access}
                className={fallback === access ? `is-on${access === "write" ? " is-write" : ""}` : ""}
                onClick={() => fallback !== access && change(db.setDefault(project.id, c.id, access))}
              >
                <strong>{t(name)}</strong>
                <small>{t(hint)}</small>
              </button>
            ))}
          </div>
          {fallback === "write" && (
            <p className="db-warn">
              <TriangleAlert size={13} strokeWidth={2} />
              {t("db.writeDefaultWarning")}
            </p>
          )}
        </div>
      </section>
      <section className="db-section">
        <h4>{t("db.ownSettings")}</h4>
        <div className="db-card">
          {project.tasks.length === 0 && <div className="db-card-row db-hint">{t("db.noTasks")}</div>}
          {project.tasks.length > 0 && own.length === 0 && <div className="db-card-row db-hint">{t("db.allDefault")}</div>}
          {own.map((task) => {
            const grant = grantOf(task.id);
            return (
              <div key={task.id} className={`db-card-row${task.id === first ? " is-first" : ""}`}>
                <span className="grow db-task">
                  <span className="db-task-title">
                    <span className="db-task-id">#{task.id}</span>
                    <span className="ellipsis" title={title(task)}>
                      {title(task)}
                    </span>
                    {task.id === first && <span className="db-tag">{t("db.openedFrom")}</span>}
                  </span>
                  <small className="db-hint">
                    {grant && grant.used > 0 && grant.last !== null
                      ? t("db.used", { count: grant.used, time: ago(grant.last, locale) })
                      : t("db.notUsed")}
                  </small>
                </span>
                {grant?.overridden && (
                  <button className="link-btn" onClick={() => change(db.inherit(task.id, c.id))}>
                    {t("db.useDefault")}
                  </button>
                )}
                <AccessPicker
                  label={`#${task.id}`}
                  value={grant?.access ?? null}
                  onChange={(a) => change(db.grant(project.id, task.id, c.id, a))}
                />
              </div>
            );
          })}
          {rest.length > 0 && (
            <button className="db-rest" aria-expanded={restOpen} onClick={() => setRestOpen(!restOpen)}>
              <ChevronRight size={12} strokeWidth={2.2} className={restOpen ? "is-open" : ""} />
              {t("db.restTasks", { count: rest.length, access: levelName(fallback) })}
            </button>
          )}
          {restOpen &&
            rest.map((task) => (
              <div key={task.id} className="db-rest-row">
                <span className="db-task-id">#{task.id}</span>
                <span className="grow ellipsis" title={title(task)}>
                  {title(task)}
                </span>
                <button className="link-btn" onClick={() => change(db.grant(project.id, task.id, c.id, fallback))}>
                  {t("db.setOwn")}
                </button>
              </div>
            ))}
        </div>
      </section>
    </div>
  );
}

/** A table in the list. */
interface TableItem {
  schema: string;
  table: string;
}

/** The query tab: the connection's tables on the left (open one for its columns, double-click for its first
 *  rows), the SQL and its results on the right. ⌘↵ runs read-only, ⌘⇧↵ may write; with text selected only the
 *  selection runs. Stays mounted, so the SQL, results and tables survive switching tabs. */
export function QueryPane({
  dock,
  project,
  connection: c,
  active,
  sql,
  setSql,
}: {
  project: string;
  connection: DatabaseConnection;
  active: boolean;
  sql: string;
  setSql(sql: string): void;
  dock?: {
    tables: boolean;
    reference(table: TableItem): void;
    result(sql: string, data: DatabaseResult, reveal: boolean): void;
    error(sql: string, error: string): void;
    editor(): void;
  };
}) {
  const db = useDatabase();
  const t = useT();
  const [result, setResult] = useState<DatabaseResult | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [failedSql, setFailedSql] = useState("");
  const [selection, setSelection] = useState(false);
  const [copied, setCopied] = useState(false);
  const [tables, setTables] = useState<TableItem[] | null>(null);
  const [tablesError, setTablesError] = useState("");
  const [filter, setFilter] = useState("");
  const [openTable, setOpenTable] = useState<string | null>(null);
  const [columns, setColumns] = useState<Record<string, [string, string][] | undefined>>({});
  const editor = useRef<HTMLTextAreaElement>(null);
  const colors = useRef<HTMLPreElement>(null);
  const [offset, setOffset] = useState(0);
  const [more, setMore] = useState(false);
  const running = useRef(false);
  const mounted = useRef(false);
  const showEditor = active && !dock?.tables;
  const showTables = active && (!dock || dock.tables);
  const reveal = useRef(showEditor);
  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);
  useEffect(() => {
    reveal.current = showEditor;
    if (showEditor) editor.current?.focus();
  }, [showEditor]);

  useEffect(() => {
    if (!showTables) return;
    let live = true;
    setTablesError("");
    setMore(false);
    const timer = window.setTimeout(() => {
      db.run(project, c.id, { action: "schema", search: filter.trim(), offset }).then(
        (r) => {
          if (!live) return;
          const page = r.rows.map((row) => ({ schema: row[0] ?? "", table: row[1] ?? "" }));
          setTables((old) => [...(old ?? []).slice(0, offset), ...page]);
          setMore(r.truncated && page.length > 0);
        },
        (e) => { if (live) setTablesError(errorMessage(t, e)); },
      );
    }, filter && !offset ? 180 : 0);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [db, showTables, project, c.id, t, filter, offset]);

  const run = useCallback(
    async (action: "query" | "execute", text: string) => {
      if (!text.trim() || running.current) return;
      running.current = true;
      setBusy(true);
      setError("");
      try {
        const data = await db.run(project, c.id, { action, sql: text });
        if (!mounted.current) return;
        setResult(data);
        dock?.result(text, data, reveal.current);
      } catch (e) {
        setResult(null);
        setFailedSql(text);
        setError(errorMessage(t, e));
      } finally {
        running.current = false;
        setBusy(false);
      }
    },
    [db, project, c.id, t, dock],
  );
  /** The selected text, or all of it. */
  const statement = () => {
    const el = editor.current;
    return el && el.selectionStart !== el.selectionEnd ? sql.slice(el.selectionStart, el.selectionEnd) : sql;
  };
  // Qualify previews to avoid relying on the session search path.
  const quote = (name: string) =>
    c.target.kind === "mysql" || c.target.kind === "mariadb" ? `\`${name.replace(/`/g, "``")}\`` : `"${name.replace(/"/g, '""')}"`;
  const plain = (schema: string) => ["main", "public", ""].includes(schema);
  const qualified = (p: TableItem) => (!p.schema ? quote(p.table) : `${quote(p.schema)}.${quote(p.table)}`);
  const keyOf = (p: TableItem) => JSON.stringify([p.schema, p.table]);
  const toggle = (p: TableItem) => {
    const key = keyOf(p);
    setOpenTable((k) => (k === key ? null : key));
    if (columns[key]) return;
    const describe = async () => {
      const fields: [string, string][] = [];
      while (mounted.current) {
        const page = await db.run(project, c.id, { action: "schema", schema: p.schema, table: p.table, offset: fields.length });
        for (const row of page.rows) fields.push([row[0] ?? "", row[1] ?? ""]);
        if (!page.truncated || !page.rows.length) break;
      }
      setColumns((all) => ({ ...all, [key]: fields }));
    };
    void describe().catch((e) => setTablesError(errorMessage(t, e)));
  };
  const preview = (p: TableItem) => {
    if (running.current) return;
    const text = `SELECT * FROM ${qualified(p)} LIMIT 100`;
    setSql(text);
    dock?.editor();
    void run("query", text);
  };
  const copy = () => {
    if (!result) return;
    const cell = (v: string | null) => (v ?? "").replace(/[\t\r\n]+/g, " ");
    const lines = [result.columns.map(cell), ...result.rows.map((r) => r.map(cell))].map((r) => r.join("\t"));
    void navigator.clipboard.writeText(lines.join("\n")).then(() => {
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    });
  };
  return (
    <div className="db-query" hidden={!active}>
      <aside hidden={!!dock && !dock.tables} className="db-tables" aria-label={t("db.tabSchema")}>
        <label className="db-filter">
          <Search size={12} strokeWidth={2} />
          <input value={filter} placeholder={t("db.filterTables")} aria-label={t("db.filterTables")} onChange={(e) => {
            setFilter(e.target.value);
            setTables(null);
            setOffset(0);
            setMore(false);
          }} />
        </label>
        <div className="db-table-list">
          {!tables && !tablesError && <small className="db-hint">{t("common.pleaseWait")}</small>}
          {tablesError && <small className="db-hint is-bad">{tablesError}</small>}
          {tables?.map((p) => {
            const key = keyOf(p);
            const isOpen = openTable === key;
            return (
              <div key={key}>
                <button
                  className={isOpen ? "is-on" : ""}
                  title={t("db.tableHint")}
                  aria-expanded={isOpen}
                  onClick={() => toggle(p)}
                  onDoubleClick={() => preview(p)}
                >
                  <ChevronRight size={11} strokeWidth={2.4} className={isOpen ? "is-open" : ""} />
                  <span className="ellipsis">
                    {!plain(p.schema) && <span className="dim">{p.schema}.</span>}
                    {p.table}
                  </span>
                </button>
                {isOpen && (
                  <div className="db-columns-list">
                    {dock && <div className="db-actions">
                      <button onClick={() => dock.reference(p)}>{t("context.add")}</button>
                      <button disabled={busy} onClick={() => preview(p)}>{t("db.preview")}</button>
                    </div>}
                    {!columns[key] && <small className="db-hint">{t("common.pleaseWait")}</small>}
                    {columns[key]?.map(([name, type]) => (
                      <span key={name}>
                        <span>{name}</span>
                        <span className="dim">{type}</span>
                      </span>
                    ))}
                  </div>
                )}
              </div>
            );
          })}
          {more && <button onClick={() => setOffset(tables?.length ?? 0)}>{t("common.more")}</button>}
        </div>
      </aside>
      <section hidden={dock?.tables} className="db-editor">
        <div className="db-sql-box">
        <pre className="db-sql db-sql-colors" aria-hidden="true" ref={colors}>
          {highlight(sql)}
          {"\n"}
        </pre>
        <textarea
          ref={editor}
          aria-label="SQL"
          className="db-sql db-sql-input"
          spellCheck={false}
          onScroll={(e) => {
            // The colored copy underneath follows the text box.
            colors.current?.scrollTo(e.currentTarget.scrollLeft, e.currentTarget.scrollTop);
          }}
          placeholder={t("db.sqlPlaceholder", { keys: kbd("⌘↵") })}
          value={sql}
          onChange={(e) => setSql(e.target.value)}
          onSelect={(e) => setSelection(e.currentTarget.selectionStart !== e.currentTarget.selectionEnd)}
          onKeyDown={(e) => {
            if (composing(e.nativeEvent) || busy) return;
            if (matches(e.nativeEvent, "⌘↵")) {
              e.preventDefault();
              void run("query", statement());
            } else if (!dock && matches(e.nativeEvent, "⌘⇧↵")) {
              e.preventDefault();
              void run("execute", statement());
            }
          }}
        />
        </div>
        <div className="db-actions">
          <button className="btn primary" disabled={busy || !sql.trim()} onClick={() => void run("query", statement())}>
            <Play size={12} strokeWidth={2} />
            {t("db.run")}
            <kbd>{kbd("⌘↵")}</kbd>
          </button>
          {!dock && (<button
            className="btn db-write-btn"
            title={t("db.executeHint")}
            disabled={busy || !sql.trim()}
            onClick={() => void run("execute", statement())}
          >
            <SquarePen size={12} strokeWidth={2} />
            {t("db.executeWrite")}
            <kbd>{kbd("⌘⇧↵")}</kbd>
          </button>)}
          {selection && <small className="db-hint">{t("db.selectionHint")}</small>}
          <span className="grow" />
          {busy ? (
            <small className="db-hint">{t("common.pleaseWait")}</small>
          ) : (
            result && (
              <>
                <small className="db-hint">
                  {t("db.result", { count: result.rows.length, ms: result.elapsedMs })}
                  {result.affected !== null && ` · ${t("db.affected", { count: result.affected })}`}
                  {result.truncated && ` · ${t("db.limited")}`}
                </small>
                {result.columns.length > 0 && (
                  <button className="icon-btn" title={t(copied ? "db.copied" : "db.copyTable")} aria-label={t("db.copyTable")} onClick={copy}>
                    {copied ? <Check size={14} strokeWidth={2} /> : <Copy size={14} strokeWidth={1.75} />}
                  </button>
                )}
              </>
            )
          )}
        </div>
        {error && (
          <p role="alert" className="db-error">
            {error}
          </p>
        )}
        {error && dock && <button className="link-btn" onClick={() => dock.error(failedSql, error)}>{t("context.add")}</button>}
        {result ? <ResultTable result={result} /> : !error && <div className="db-empty">{t("db.emptyResult")}</div>}
      </section>
    </div>
  );
}

const KEYWORDS = new Set(
  (
    "select from where and or not in is null as order by group having limit offset insert into values update set " +
    "delete create table alter drop index view join left right inner outer full cross on using distinct union all " +
    "case when then else end asc desc between like ilike exists with returning primary key foreign references " +
    "default true false interval begin commit rollback explain analyze show describe pragma add column constraint " +
    "unique check cascade if replace truncate grant revoke"
  ).split(" "),
);

/** SQL colored for the copy under the editor: keywords, strings, numbers and comments. Quoted names stay plain. */
function highlight(sql: string) {
  const parts: React.ReactNode[] = [];
  const token = /(--[^\n]*|\/\*[\s\S]*?(?:\*\/|$))|('(?:[^']|'')*'?)|("(?:[^"]|"")*"?|`[^`]*`?)|(\b\d+(?:\.\d+)?\b)|(\b[A-Za-z_]+\b)/g;
  let at = 0;
  for (const m of sql.matchAll(token)) {
    const [text, comment, string, , number, word] = m;
    const kind = comment ? "cmt" : string ? "str" : number ? "num" : word && KEYWORDS.has(word.toLowerCase()) ? "kw" : null;
    if (!kind) continue;
    if (m.index > at) parts.push(sql.slice(at, m.index));
    parts.push(
      <span key={m.index} className={`db-tok-${kind}`}>
        {text}
      </span>,
    );
    at = m.index + text.length;
  }
  parts.push(sql.slice(at));
  return parts;
}

/** A result grid with optional row selection in the task workspace. */
export function ResultTable({ result, selected, onPick }: {
  result: DatabaseResult;
  selected?: number[];
  onPick?(row: number, extend: boolean): void;
}) {
  if (result.columns.length === 0) return null;
  return (
    <div className="db-grid selectable">
      <table>
        <thead>
          <tr>
            <th className="db-rownum" />
            {result.columns.map((v, i) => (
              <th key={i}>{v}</th>
            ))}
          </tr>
        </thead>
        <tbody>
          {result.rows.map((r, i) => (
            <tr key={i} className={selected?.includes(i) ? "is-chosen" : ""} onClick={onPick ? e => onPick(i, e.shiftKey) : undefined}>
              <td className="db-rownum">{onPick ? <button aria-pressed={selected?.includes(i)}>{i + 1}</button> : i + 1}</td>
              {r.map((v, j) => (
                <td key={j} title={v ?? "NULL"}>
                  {v === null ? <em>NULL</em> : v}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/** 执行记录（只在这次打开 Duolo 期间）：谁执行的、成没成功，点一条放回查询页。 */
function HistoryList({ project, connection, onPick }: { project: string; connection: string; onPick(sql: string): void }) {
  const db = useDatabase();
  const t = useT();
  const [history, setHistory] = useState<DatabaseRecord[] | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    let live = true;
    db.history(project, connection).then(
      (records) => { if (live) setHistory(records); },
      (e) => { if (live) setError(errorMessage(t, e)); },
    );
    return () => { live = false; };
  }, [db, project, connection, t]);
  if (error)
    return (
      <p role="alert" className="db-error db-main-error">
        {error}
      </p>
    );
  if (!history) return <small className="db-hint db-wait">{t("common.pleaseWait")}</small>;
  if (history.length === 0) return <div className="db-empty db-pane">{t("db.noHistory")}</div>;
  return (
    <div className="db-pane db-history">
      {history.map((h, i) => (
        <button key={i} className="db-record" disabled={!h.sql || !h.complete || h.parameterized} onClick={() => onPick(h.sql)}>
          <span className="db-record-meta">
            <span className={h.success ? "ok" : "bad"}>{h.success ? "✓" : "✕"}</span>
            {!h.complete && t("db.limited") + " · "}
            {h.parameterized && t("db.parametersOmitted") + " · "}
            {new Date(h.time * 1000).toLocaleTimeString()} · {h.task ? `#${h.task}` : t("db.fromYou")}
          </span>
          <code>{h.sql || t("db.tabSchema")}</code>
        </button>
      ))}
    </div>
  );
}

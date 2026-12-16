import { useEffect, useRef, useState } from "react";
import { ChevronRight, Plus, Trash2, TriangleAlert } from "lucide-react";

import { useT } from "../i18n";
import { api, type CustomAgent, type LaunchSettings, type Permission } from "../lib/api";
import {
  agentPermission,
  loadLaunchSettings,
  permissionHint,
  permissionName,
  permissionsOf,
  PERMISSIONS,
  quotesClosed,
  saveLaunchSettings,
} from "../lib/permissions";
import { agentEnabled, allPlugins, loadPlugins, usePluginsRevision } from "../lib/plugins";
import { AgentIcon } from "./AgentIcon";

/**
 * 设置里的"Agent"：不问你能做多少事（所有 Agent 一起设，五档直接列出来），每种 Agent 单独的权限、启动时多带的参数和
 * 环境变量（收起时一行摘要，点开再改）。规则见 `crates/duolo-engine/src/permissions.rs`。
 */
export function AgentSettings({ onError }: { onError(err: unknown): void }) {
  const t = useT();
  const [settings, setSettings] = useState<LaunchSettings | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  usePluginsRevision();
  const agents = allPlugins().filter((p) => p.id !== "shell" && agentEnabled(p.id));

  useEffect(() => {
    loadLaunchSettings().then(setSettings, onError);
  }, [onError]);

  const save = (next: LaunchSettings) => {
    setSettings(next);
    saveLaunchSettings(next).catch(onError);
  };

  if (!settings) return <p className="settings-hint">{t("common.pleaseWait")}</p>;
  return (
    <>
      <div className="settings-group-title">{t("agentSettings.permission")}</div>
      <div className="settings-card settings-choices" role="radiogroup" aria-label={t("agentSettings.permission")}>
        {PERMISSIONS.map((p) => (
          <label key={p} className="settings-row settings-choice">
            <input
              type="radio"
              name="agent-permission"
              checked={settings.permission === p}
              onChange={() => save({ ...settings, permission: p as Permission })}
            />
            <span className="grow">
              {permissionName(t, p)}
              <span className="settings-hint">{permissionHint(t, p)}</span>
            </span>
          </label>
        ))}
      </div>
      {settings.permission === "full" && (
        <div className="settings-note is-danger">
          <TriangleAlert size={13} strokeWidth={1.75} />
          <span className="grow">{t("agentSettings.fullWarning")}</span>
        </div>
      )}
      <p className="settings-hint settings-after">{t("agentSettings.scheduled")}</p>
      <div className="settings-group-title">{t("agentSettings.each")}</div>
      <div className="settings-card settings-folds">
        {agents.map((p) => (
          <AgentLaunch
            key={p.id}
            agent={p.id}
            name={p.name}
            custom={p.custom}
            settings={settings}
            open={open === p.id}
            onToggle={() => setOpen((o) => (o === p.id ? null : p.id))}
            onSave={save}
            onError={onError}
          />
        ))}
      </div>
      <AddAgent
        onAdded={(id) => setOpen(id)}
        onError={onError}
      />
    </>
  );
}

const NO_AGENT: CustomAgent = { name: "", command: "", prompt: "paste", promptFlag: "", fullAccess: "" };

/** Adds a command-line agent Duolo has no adapter for (written to `~/.duolo/agents`, docs/agents.md). */
function AddAgent({ onAdded, onError }: { onAdded(id: string): void; onError(err: unknown): void }) {
  const t = useT();
  const [draft, setDraft] = useState<CustomAgent | null>(null);
  const [busy, setBusy] = useState(false);
  if (!draft) {
    return (
      <div className="settings-actions">
        <span className="grow settings-hint">{t("agentSettings.addHint")}</span>
        <button className="btn small" onClick={() => setDraft(NO_AGENT)}>
          <Plus size={13} strokeWidth={2} />
          {t("agentSettings.add")}
        </button>
      </div>
    );
  }
  const set = (patch: Partial<CustomAgent>) => setDraft({ ...draft, ...patch });
  const ready =
    !!draft.name.trim() && !!draft.command.trim() && (draft.prompt !== "flag" || !!draft.promptFlag.trim());
  const add = async () => {
    setBusy(true);
    try {
      const id = await api.addAgent(draft);
      await loadPlugins();
      setDraft(null);
      onAdded(id);
    } catch (err) {
      onError(err);
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
      <div className="settings-group-title">{t("agentSettings.addTitle")}</div>
      <div className="settings-card settings-form">
        <label className="settings-field">
          <span>{t("agentSettings.addName")}</span>
          <input value={draft.name} autoFocus placeholder="Rovo Dev" onChange={(e) => set({ name: e.target.value })} />
        </label>
        <label className="settings-field">
          <span>{t("agentSettings.addCommand")}</span>
          <input
            value={draft.command}
            spellCheck={false}
            placeholder="acli rovodev run"
            onChange={(e) => set({ command: e.target.value })}
          />
          <span className="settings-hint">
            {quotesClosed(draft.command) ? t("agentSettings.addCommandHint") : t("agentSettings.argsUnclosed")}
          </span>
        </label>
        <label className="settings-row">
          <span className="grow">{t("agentSettings.addPrompt")}</span>
          <select value={draft.prompt} onChange={(e) => set({ prompt: e.target.value as CustomAgent["prompt"] })}>
            <option value="paste">{t("agentSettings.addPromptPaste")}</option>
            <option value="argument">{t("agentSettings.addPromptArgument")}</option>
            <option value="flag">{t("agentSettings.addPromptFlag")}</option>
          </select>
        </label>
        {draft.prompt === "flag" && (
          <label className="settings-field">
            <span>{t("agentSettings.addPromptOption")}</span>
            <input
              value={draft.promptFlag}
              spellCheck={false}
              placeholder="--prompt="
              onChange={(e) => set({ promptFlag: e.target.value })}
            />
          </label>
        )}
        <label className="settings-field">
          <span>{t("agentSettings.addFull", { mode: permissionName(t, "full") })}</span>
          <input
            value={draft.fullAccess}
            spellCheck={false}
            placeholder="--yolo"
            onChange={(e) => set({ fullAccess: e.target.value })}
          />
          <span className="settings-hint">{t("agentSettings.addFullHint")}</span>
        </label>
        <div className="settings-form-actions">
          <button className="btn small" onClick={() => setDraft(null)}>
            {t("common.cancel")}
          </button>
          <button className="btn small primary" disabled={!ready || busy} onClick={() => void add()}>
            {t("agentSettings.addConfirm")}
          </button>
        </div>
      </div>
    </>
  );
}

function AgentLaunch({
  agent,
  name,
  custom,
  settings,
  open,
  onToggle,
  onSave,
  onError,
}: {
  agent: string;
  name: string;
  custom: boolean;
  settings: LaunchSettings;
  open: boolean;
  onToggle(): void;
  onSave(next: LaunchSettings): void;
  onError(err: unknown): void;
}) {
  const t = useT();
  // Removing asks for a second click within a few seconds.
  const [confirming, setConfirming] = useState(false);
  useEffect(() => {
    if (!confirming) return;
    const timer = setTimeout(() => setConfirming(false), 4000);
    return () => clearTimeout(timer);
  }, [confirming]);
  const remove = () => {
    if (!confirming) {
      setConfirming(true);
      return;
    }
    api.removeAgent(agent).then(loadPlugins).catch(onError);
  };
  // 编辑中的参数和环境变量，离开输入框时保存。
  const [args, setArgs] = useState(settings.agentArgs[agent] ?? "");
  const [env, setEnv] = useState(() => envText(settings.agentEnv[agent]));
  const own = settings.agentPermissions[agent];
  const levels = permissionsOf(agent);
  const badEnv = parseEnv(env).bad;

  const setPermission = (value: string) => {
    const agentPermissions = { ...settings.agentPermissions };
    if (value === "") delete agentPermissions[agent];
    else agentPermissions[agent] = value as Permission;
    onSave({ ...settings, agentPermissions });
  };
  /** Saves what was typed into the arguments and environment boxes, when it differs from what's saved. */
  const flush = (current: { settings: LaunchSettings; args: string; env: string }) => {
    const { settings: saved } = current;
    const vars = parseEnv(current.env).vars;
    const argsChanged = (saved.agentArgs[agent] ?? "") !== current.args;
    const envChanged = JSON.stringify(vars) !== JSON.stringify(saved.agentEnv[agent] ?? {});
    if (!argsChanged && !envChanged) return;
    onSave({
      ...saved,
      ...(argsChanged && { agentArgs: { ...saved.agentArgs, [agent]: current.args } }),
      ...(envChanged && { agentEnv: { ...saved.agentEnv, [agent]: vars } }),
    });
  };
  const saveArgs = () => flush({ settings, args, env });
  const saveEnv = saveArgs;
  // Closing settings doesn't blur the box first: save on the way out too.
  const latest = useRef({ settings, args, env });
  latest.current = { settings, args, env };
  const flushRef = useRef(flush);
  flushRef.current = flush;
  useEffect(() => () => flushRef.current(latest.current), []);

  const sameAsAll = t("agentSettings.sameAsAll", { mode: permissionName(t, settings.permission) });
  const envCount = Object.keys(settings.agentEnv[agent] ?? {}).length;
  const summary = [
    own ? permissionName(t, own) : sameAsAll,
    (settings.agentArgs[agent] ?? "").trim() && t("agentSettings.withArgs"),
    envCount > 0 && t("agentSettings.envCount", { count: envCount }),
  ]
    .filter(Boolean)
    .join(" · ");

  return (
    <div className="settings-fold">
      <button className="settings-fold-head" aria-expanded={open} onClick={onToggle}>
        <AgentIcon kind={agent} size={14} />
        <span className="grow">
          {name}
          <span className="settings-hint">{summary}</span>
        </span>
        <ChevronRight size={13} strokeWidth={2} className={open ? "is-open" : ""} />
      </button>
      {open && (
        <div className="settings-fold-body">
          <label className="settings-row">
            <span className="grow">{t("agentSettings.permissionOf", { agent: name })}</span>
            <select value={own ?? ""} onChange={(e) => setPermission(e.target.value)}>
              <option value="">{sameAsAll}</option>
              {levels.map((p) => (
                <option key={p} value={p}>
                  {permissionName(t, p)}
                </option>
              ))}
            </select>
          </label>
          {!levels.includes(agentPermission(settings, agent)) && (
            <span className="settings-hint">
              {t("agentSettings.unsupported", { agent: name, mode: permissionName(t, agentPermission(settings, agent)) })}
            </span>
          )}
          <label className="settings-field">
            <span>{t("agentSettings.args")}</span>
            <input
              value={args}
              spellCheck={false}
              placeholder={t("agentSettings.argsPlaceholder")}
              onChange={(e) => setArgs(e.target.value)}
              onBlur={saveArgs}
            />
            <span className="settings-hint">
              {quotesClosed(args) ? t("agentSettings.argsHint") : t("agentSettings.argsUnclosed")}
            </span>
          </label>
          <label className="settings-field">
            <span>{t("agentSettings.env")}</span>
            <textarea
              value={env}
              rows={Math.max(2, env.split("\n").length)}
              spellCheck={false}
              placeholder={t("agentSettings.envPlaceholder")}
              onChange={(e) => setEnv(e.target.value)}
              onBlur={saveEnv}
            />
            <span className="settings-hint">
              {badEnv.length > 0 ? t("agentSettings.envInvalid", { lines: badEnv.join(", ") }) : t("agentSettings.envHint")}
            </span>
          </label>
          {custom && (
            <div className="settings-row">
              <span className="grow settings-hint">{t("agentSettings.customHint")}</span>
              <button className={`btn small${confirming ? " danger" : ""}`} onClick={remove}>
                <Trash2 size={13} strokeWidth={1.75} />
                {confirming ? t("agentSettings.removeConfirm") : t("agentSettings.remove")}
              </button>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

const envText = (vars: Record<string, string> | undefined) =>
  Object.entries(vars ?? {})
    .map(([k, v]) => `${k}=${v}`)
    .join("\n");

/** 每行一个 `名字=值`；名字不合法的行记下行号，不保存。 */
function parseEnv(text: string) {
  const vars: Record<string, string> = {};
  const bad: number[] = [];
  text.split("\n").forEach((line, i) => {
    if (!line.trim()) return;
    const at = line.indexOf("=");
    const name = at > 0 ? line.slice(0, at).trim() : "";
    if (/^[A-Za-z_][A-Za-z0-9_]*$/.test(name)) vars[name] = line.slice(at + 1);
    else bad.push(i + 1);
  });
  return { vars, bad };
}

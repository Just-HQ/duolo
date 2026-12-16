import { useCallback, useEffect, useRef, useState } from "react";
import { Accessibility, Bell, Folder, HardDrive, Mic } from "lucide-react";

import { useT } from "../i18n";
import { api, type NotificationSettings } from "../lib/api";
import { useModalFocus } from "../lib/modal";
import { isMac } from "../lib/platform";
import { accessPanes, hasSeenAccess, markAccessSeen, needsNotificationReminder, permissionAction, type AccessPane, type AccessPrompt } from "../lib/systemAccess";

/** A task has started. Explain once why notifications matter, unless disabled in Duolo. */
export async function remindForTask(show: (prompt: AccessPrompt) => void) {
  if (!isMac || hasSeenAccess("notifications")) return;
  const settings = await api.notificationSettings().catch(() => null);
  if (settings && needsNotificationReminder(settings) && !hasSeenAccess("notifications")) {
    markAccessSeen("notifications");
    show("notifications");
  }
}

const entries = {
  disk: [HardDrive, "access.disk", "access.diskHint"],
  files: [Folder, "access.files", "macos.appDataUsage"],
  notifications: [Bell, "settings.notifications", "access.alerts"],
  microphone: [Mic, "access.microphone", "macos.microphoneUsage"],
  accessibility: [Accessibility, "access.accessibility", "access.accessibilityHint"],
} as const;

/** The permissions the OS reports, and Duolo can ask for itself. */
function statusOf(settings: NotificationSettings | undefined, pane: AccessPane) {
  if (pane === "notifications") return settings?.permission;
  return pane === "microphone" || pane === "accessibility" ? settings?.[pane] : undefined;
}

interface Props {
  onError(err: unknown): void;
  prompt?: AccessPrompt;
  onInitialSettings?(settings: NotificationSettings): void;
  accessPath?: string;
}

export function AccessRows({ prompt = "intro", onError, onInitialSettings, accessPath }: Props) {
  const t = useT();
  const [settings, setSettings] = useState<NotificationSettings>();
  const [busy, setBusy] = useState<AccessPane>();
  const [failed, setFailed] = useState(false);
  const revision = useRef(0);
  const initialized = useRef(false);
  const [check, setCheck] = useState<{path: string; readable: boolean}>();
  const recheck = useRef(false);
  const checkRevision = useRef(0);
  const checkPath = useCallback(async () => {
    if (!accessPath) return;
    const id = ++checkRevision.current;
    const readable = await api.pathReadable(accessPath).catch(() => false);
    if (id === checkRevision.current) setCheck({path: accessPath, readable});
  }, [accessPath]);
  const refresh = useCallback(async () => {
    const id = ++revision.current;
    try {
      const next = await api.notificationSettings();
      if (id === revision.current) {
        setSettings(next);
        // A later OS status refresh may have captured old notification preferences.
        if (!initialized.current) onInitialSettings?.(next);
        initialized.current = true;
      }
    } catch (err) {
      if (id === revision.current) {
        setFailed(true);
        onError(err);
      }
    }
  }, [onError, onInitialSettings]);

  useEffect(() => {
    void refresh();
    const focus = () => {
      void refresh();
      if (recheck.current) {
        recheck.current = false;
        void checkPath();
      }
    };
    window.addEventListener("focus", focus);
    return () => {
      revision.current++;
      checkRevision.current++;
      window.removeEventListener("focus", focus);
    };
  }, [refresh, checkPath]);

  const manage = async (pane: AccessPane, request: boolean) => {
    setBusy(pane);
    try {
      if (request && (pane === "notifications" || pane === "microphone" || pane === "accessibility")) {
        await api.requestSystemPermission(pane);
        await refresh();
      } else {
        if (pane === "disk" || pane === "files") recheck.current = true;
        await api.openSystemSettings(pane);
      }
    } catch (err) {
      onError(err);
    } finally {
      setBusy(undefined);
    }
  };

  return (
    <div className="settings-card access-rows">
      {accessPanes(isMac, prompt).map((pane) => {
        const [Icon, title, hint] = entries[pane];
        const status = statusOf(settings, pane);
        const request = permissionAction(status) === "request";
        return (
          <div className="settings-row" key={pane}>
            <Icon size={16} strokeWidth={1.7} aria-hidden />
            <span id={`access-${pane}`} className="grow">
              {t(title)}
              {status === "granted" && <span className="access-on">{t("mobile.notify.on")}</span>}
              {status === "denied" && <span className="access-off">{t("access.off")}</span>}
              <span className="settings-hint">{t(pane === "notifications" && status === "denied" ? "settings.notifyDenied" : hint)}</span>
              {pane === "disk" && accessPath && (
                <>
                  <button className="link-btn" title={accessPath} onClick={() => void checkPath()}>{t("access.checkPath")}</button>
                  {check?.path === accessPath && (
                    <span role="status" className="settings-hint selectable">
                      {t(check.readable ? "access.readable" : "error.cannotOpenFile", { path: accessPath })}
                    </span>
                  )}
                </>
              )}
            </span>
            <button
              aria-describedby={`access-${pane}`}
              className={pane === "disk" || request ? "btn primary small" : "btn small"}
              disabled={!!busy || (isMac && !failed && !settings && pane !== "disk" && pane !== "files")}
              onClick={() => void manage(pane, request)}>
              {t(busy === pane ? "common.pleaseWait" : request ? "settings.notifyTurnOn" : "voice.openSettings")}
            </button>
          </div>
        );
      })}
    </div>
  );
}

export function AccessDialog({ prompt, onClose, onError }: Props & { prompt: AccessPrompt; onClose(): void }) {
  const t = useT();
  const done = useRef<HTMLButtonElement>(null);
  useModalFocus(done);
  const close = () => {
    if (prompt === "intro") markAccessSeen("intro");
    onClose();
  };
  return (
    <div className="scrim access-scrim" onKeyDown={(e) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        close();
      }
    }}>
      <div className="dialog access-dialog" role="dialog" aria-modal="true" aria-labelledby="access-title">
        <h2 id="access-title">{t("access.title")}</h2>
        {prompt === "intro" && <p>{t("onboard.skipNote")}</p>}
        {typeof prompt === "object" && <p className="selectable">{prompt.folderError}</p>}
        {prompt === "microphone" && <p>{t("voice.permission")}</p>}
        <AccessRows prompt={prompt} onError={onError} accessPath={typeof prompt === "object" ? prompt.path : undefined} />
        <div className="dialog-actions">
          <button className="btn" ref={done} onClick={close}>{t(prompt === "intro" ? "onboard.next" : "voice.dismiss")}</button>
        </div>
      </div>
    </div>
  );
}

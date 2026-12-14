import { useEffect, useState } from "react";
import { ArrowUp, Check, Mic, Settings2, Trash2, Undo2, X } from "lucide-react";

import { useT } from "../i18n";
import { pollVisible } from "../lib/visibility";
import { api, type AgentRef } from "../lib/api";
import * as terminals from "../lib/terminals";
import type { Voice } from "../lib/voice";
import { useTalkKey } from "../lib/voiceSwitch";

/** 终端区域的上、左内边距，和 .terminal-wrap 保持一致。 */
const PAD_TOP = 10;
const PAD_LEFT = 16;
const ICON = { size: 14, strokeWidth: 1.75 } as const;

/**
 * 语音的入口和状态，都在 Agent 的输入块上：输入框空着（连 Agent 的灰字提示都没有）时，提示符后面灰着写"按 ⌥Space 说话"；
 * 录音时输入块变成录音条（听到的文字、波形、计时，右边是丢弃 / 插入 / 插入并发送三个图标）；插入后右上角出现换回原话和撤销。
 */
export function VoiceBar({ agent, voice, onError }: {
  agent: AgentRef;
  voice: Voice;
  onError(err: unknown): void;
}) {
  const t = useT();
  const key = useTalkKey();
  const block = useInputBlock(agent);
  // Keep the microphone indicator visible even while the terminal has no input block.
  const anchor = block
    ? { bottom: `calc(100% - ${block.top + PAD_TOP + block.height}px)`, minHeight: block.height }
    : { bottom: PAD_TOP };
  const { phase, notice } = voice;
  const forAgent = voice.targetKind !== "text";

  if ((phase.kind === "recording" || phase.kind === "connecting") && forAgent) {
    return (
      <div className="voice-bar is-live" style={anchor}>
        <div className="voice-text">
          {notice === "silent" ? (
            <span className="voice-silent">
              {t("voice.silent")}
              <button
                className="icon-btn"
                title={t("voice.soundSettings")}
                onClick={() => void api.openSystemSettings("sound").catch(onError)}
              >
                <Settings2 {...ICON} />
              </button>
            </span>
          ) : (
            voice.heard || <span className="voice-placeholder">{t(phase.kind === "connecting" ? "voice.recordingConnecting" : "voice.listening")}</span>
          )}
        </div>
        <div className="voice-controls">
          <span className="rec-dot" />
          <Waveform levels={voice.levels} silent={notice === "silent"} />
          <Elapsed since={phase.since} />
          <span className="grow" />
          <button className="icon-btn" title={t("voice.discard")} onClick={voice.cancel}>
            <X {...ICON} />
          </button>
          <button className="icon-btn strong" title={t("voice.insert", { key })} onClick={() => voice.finish(false)}>
            <Check {...ICON} />
          </button>
          <button className="icon-btn solid" title={t("voice.send")} onClick={() => voice.finish(true)}>
            <ArrowUp size={14} strokeWidth={2.2} />
          </button>
        </div>
      </div>
    );
  }

  if (phase.kind !== "idle" && forAgent) {
    return (
      <div className="voice-bar" style={anchor}>
        <span className="status status-running" />
        <span className="voice-placeholder">{t(phase.kind === "starting" ? "common.pleaseWait" : "voice.processing")}</span>
        {phase.kind !== "processing" && <button className="icon-btn" title={t("voice.discard")} onClick={voice.cancel}>
          <X {...ICON} />
        </button>}
      </div>
    );
  }

  if (!block) return null;
  const top = block.top + PAD_TOP;
  const ins = voice.inserted;
  const hint = block.hint;
  return (
    <>
      {ins && ins.target.kind === "agent" && (
        <div className="voice-inserted" style={{ top: top - 34 }}>
          {ins.organized && (
            <button className="icon-btn" title={t("voice.revert")} onClick={voice.revert}>
              <Undo2 {...ICON} />
            </button>
          )}
          <button className="icon-btn" title={t("voice.undo")} onClick={voice.undo}>
            <Trash2 {...ICON} />
          </button>
        </div>
      )}
      {hint && voice.ready && (
        <span className="voice-hint" style={{ left: PAD_LEFT + hint.left, top: PAD_TOP + hint.top, height: hint.height }}>
          <Mic size={12} strokeWidth={1.75} />
          {t("voice.hold", { key })}
        </span>
      )}
    </>
  );
}

/** 音量波形：最近的音量从左到右排开。 */
export function Waveform({ levels, silent }: { levels: number[]; silent?: boolean }) {
  const bars = [...Array(Math.max(0, 16 - levels.length)).fill(0), ...levels.slice(-16)];
  return (
    <span className={`waveform ${silent ? "is-silent" : ""}`} aria-hidden>
      {bars.map((level, i) => (
        <span key={i} style={{ height: 2 + Math.round(level * 14) }} />
      ))}
    </span>
  );
}

function Elapsed({ since }: { since: number }) {
  const [, tick] = useState(0);
  useEffect(() => pollVisible(() => tick((n) => n + 1), 500, false), []);
  const secs = Math.floor((Date.now() - since) / 1000);
  return (
    <span className="voice-time">
      {Math.floor(secs / 60)}:{String(secs % 60).padStart(2, "0")}
    </span>
  );
}

/** Agent 输入块的位置，画面变化时更新。 */
function useInputBlock(agent: AgentRef) {
  const [pos, setPos] = useState<ReturnType<typeof terminals.inputBlock>>(null);
  useEffect(() => {
    const update = () =>
      setPos((old) => {
        const next = terminals.inputBlock(agent);
        return JSON.stringify(old) === JSON.stringify(next) ? old : next;
      });
    update();
    return terminals.onInputBlockChange(agent, update);
  }, [agent.task, agent.agent]);
  return pos;
}

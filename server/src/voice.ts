// The relay accepts PCM audio and an optional transcript cleanup flag.
// Legacy clients can still send task hints. Never forward them to either provider.
// Client: {"type":"start","organize":true}, PCM16 mono at 16 kHz, {"type":"stop"}.
// Server: ready, partial, final (optionally organized), or error.
import { randomUUID } from "node:crypto";
import { gunzipSync, gzipSync } from "node:zlib";
import WebSocket, { type RawData } from "ws";
import type { Pool } from "pg";

import { organize, type OrganizeConfig } from "./organize.js";

/** 一秒钟的 PCM 有多少字节（16 kHz × 16 位 × 单声道）。 */
const BYTES_PER_SECOND = 16000 * 2;
/** 一次最长录多久，超过就当说完了。 */
const MAX_SESSION_SECONDS = 5 * 60;
/** 说完后最多等多久的最终结果。 */
const FINAL_TIMEOUT_MS = 15_000;

export interface VoiceConfig {
  /** 豆包流式识别的地址（双向流式优化版）。 */
  url: string;
  /** 豆包语音的 API Key；为空时语音识别不可用，客户端退回本地识别。 */
  apiKey: string;
  resourceId: string;
  /** 每个用户每天最多识别多少秒；匿名用户单独一个额度。 */
  dailySeconds: number;
  anonymousDailySeconds: number;
  /** 把原话整理成指令用的模型，见 organize.ts。 */
  organize: OrganizeConfig;
}

/** 客户端看到的错误码（文案在客户端）。 */
export type VoiceError = "voiceUnavailable" | "voiceQuotaExceeded" | "voiceFailed" | "badRequest";

// ---- 豆包的二进制帧 ----

const MESSAGE_FULL_CLIENT = 0x1;
const MESSAGE_AUDIO = 0x2;
const MESSAGE_ERROR = 0xf;
const SEQUENCE_POSITIVE = 0x1;
const LAST_WITHOUT_SEQUENCE = 0x2;
const LAST_WITH_SEQUENCE = 0x3;
const SERIALIZATION_JSON = 0x1;
const COMPRESSION_GZIP = 0x1;

/** 一帧：4 字节头、4 字节序号（负数表示最后一帧）、4 字节长度、内容（gzip）。 */
export function encodeFrame(kind: "start" | "audio", sequence: number, payload: Uint8Array): Buffer {
  const body = payload.byteLength > 0 ? gzipSync(payload) : Buffer.alloc(0);
  const head = Buffer.alloc(12);
  head[0] = (0x1 << 4) | 0x1;
  head[1] = ((kind === "start" ? MESSAGE_FULL_CLIENT : MESSAGE_AUDIO) << 4) | (sequence < 0 ? LAST_WITH_SEQUENCE : SEQUENCE_POSITIVE);
  head[2] = ((kind === "start" ? SERIALIZATION_JSON : 0) << 4) | (body.byteLength > 0 ? COMPRESSION_GZIP : 0);
  head.writeInt32BE(sequence, 4);
  head.writeUInt32BE(body.byteLength, 8);
  return Buffer.concat([head, body]);
}

export interface ServerFrame {
  /** 最后一帧（之后不会再有结果）。 */
  last: boolean;
  /** 整段到目前为止的文字；出错时没有。 */
  text?: string;
  /** 出错时的错误码（豆包的）。 */
  errorCode?: number;
}

export function decodeFrame(data: Buffer): ServerFrame | null {
  if (data.byteLength < 8) return null;
  const headerSize = (data[0] & 0x0f) * 4;
  const type = data[1] >> 4;
  const flags = data[1] & 0x0f;
  if (type === MESSAGE_ERROR) {
    return { last: true, errorCode: data.byteLength >= headerSize + 4 ? data.readUInt32BE(headerSize) : 0 };
  }
  let offset = headerSize;
  if (flags === SEQUENCE_POSITIVE || flags === LAST_WITH_SEQUENCE) offset += 4;
  if (data.byteLength < offset + 4) return null;
  const size = data.readUInt32BE(offset);
  offset += 4;
  let payload = data.subarray(offset, offset + size);
  if ((data[2] & 0x0f) === COMPRESSION_GZIP && payload.byteLength > 0) payload = gunzipSync(payload);
  const last = flags === LAST_WITHOUT_SEQUENCE || flags === LAST_WITH_SEQUENCE;
  if (payload.byteLength === 0) return { last };
  const event = JSON.parse(payload.toString("utf8")) as {
    result?: { text?: string; utterances?: { text?: string }[] };
    header?: { status_code?: number };
  };
  const status = event.header?.status_code;
  if (typeof status === "number" && status >= 400) return { last: true, errorCode: status };
  const result = event.result;
  const text = result?.text?.trim() || result?.utterances?.map((u) => u.text?.trim() ?? "").join("") || "";
  return { last, text };
}

// ---- 额度 ----

export const VOICE_SCHEMA = `
-- 语音识别用量：每个用户每天识别了多少秒。
create table if not exists voice_usage (
  user_id text not null,
  day date not null,
  seconds integer not null default 0,
  primary key (user_id, day)
);
`;

async function usedToday(pool: Pool, userId: string) {
  const { rows } = await pool.query("select seconds from voice_usage where user_id = $1 and day = current_date", [userId]);
  return (rows[0]?.seconds as number | undefined) ?? 0;
}

async function addUsage(pool: Pool, userId: string, seconds: number) {
  if (seconds <= 0) return;
  await pool.query(
    `insert into voice_usage (user_id, day, seconds) values ($1, current_date, $2)
     on conflict (user_id, day) do update set seconds = voice_usage.seconds + excluded.seconds`,
    [userId, seconds],
  );
}

// ---- 一次识别 ----

export interface VoiceUser {
  id: string;
  anonymous: boolean;
}

/** 连接一建立就开始收消息：校验登录、查额度要等数据库，这期间客户端发来的 start 和声音不能丢。 */
export function bufferMessages(client: WebSocket) {
  const early: [RawData, boolean][] = [];
  const collect = (data: RawData, binary: boolean) => early.push([data, binary]);
  client.on("message", collect);
  return () => {
    client.off("message", collect);
    return early;
  };
}

/** 处理一个客户端连接：等 start，连豆包，转发声音，把结果发回去。`take` 取出挂上处理函数之前收到的消息
 * （[`bufferMessages`] 收着的）：查额度也要等数据库，所以到挂上处理函数时才取，这期间来的也不丢。 */
export async function serveVoice(client: WebSocket, user: VoiceUser, config: VoiceConfig, pool: Pool, take: () => [RawData, boolean][]) {
  const send = (message: object) => client.readyState === WebSocket.OPEN && client.send(JSON.stringify(message));
  const fail = (error: VoiceError) => {
    send({ type: "error", error });
    client.close(1000);
  };
  if (!config.apiKey) return fail("voiceUnavailable");
  const limit = user.anonymous ? config.anonymousDailySeconds : config.dailySeconds;
  if ((await usedToday(pool, user.id)) >= limit) return fail("voiceQuotaExceeded");
  send({ type: "ready" });

  let upstream: WebSocket | null = null;
  let sequence = 1;
  let audioBytes = 0;
  let text = "";
  let stopped = false;
  let done = false;
  let finalTimer: NodeJS.Timeout | undefined;
  let cleanupRequested = false;
  const pending: Buffer[] = [];

  const finish = (error?: VoiceError) => {
    if (done) return;
    done = true;
    clearTimeout(finalTimer);
    const usage = addUsage(pool, user.id, Math.ceil(audioBytes / BYTES_PER_SECOND)).catch(() => {});
    upstream?.close();
    void (async () => {
      // The client's next session must see the usage from this one.
      await usage;
      if (error && !text) return fail(error);
      const organized = cleanupRequested
        ? await organize(config.organize, { text })
        : undefined;
      send({ type: "final", text, ...(organized && organized !== text ? { organized } : {}) });
      client.close(1000);
    })();
  };
  const stop = () => {
    if (stopped) return;
    stopped = true;
    finalTimer = setTimeout(() => finish(), FINAL_TIMEOUT_MS);
    if (upstream?.readyState === WebSocket.OPEN) upstream.send(encodeFrame("audio", -(sequence + 1), new Uint8Array()));
  };
  const sendAudio = (chunk: Buffer) => {
    if (stopped || done) return;
    // 一次最多这么长：豆包还没连上、声音先攒在内存里时也一样算，不能无限攒。
    if (audioBytes >= MAX_SESSION_SECONDS * BYTES_PER_SECOND) return stop();
    audioBytes += chunk.byteLength;
    if (upstream?.readyState !== WebSocket.OPEN) {
      pending.push(chunk);
      return;
    }
    sequence += 1;
    upstream.send(encodeFrame("audio", sequence, chunk));
    if (audioBytes >= MAX_SESSION_SECONDS * BYTES_PER_SECOND) stop();
  };

  const open = (cleanup: boolean) => {
    cleanupRequested = cleanup;
    upstream = new WebSocket(config.url, {
      headers: { "X-Api-Key": config.apiKey, "X-Api-Resource-Id": config.resourceId, "X-Api-Connect-Id": randomUUID() },
    });
    upstream.on("open", () => {
      const request = {
        user: { uid: user.id },
        audio: { format: "pcm", codec: "raw", rate: 16000, bits: 16, channel: 1 },
        request: {
          model_name: "bigmodel",
          // 二遍识别：边说边出字，一句说完再精识别一遍。
          enable_nonstream: true,
          enable_itn: true,
          enable_punc: true,
        },
      };
      upstream!.send(encodeFrame("start", 1, Buffer.from(JSON.stringify(request))));
      for (const chunk of pending.splice(0)) {
        sequence += 1;
        upstream!.send(encodeFrame("audio", sequence, chunk));
      }
      if (stopped) upstream!.send(encodeFrame("audio", -(sequence + 1), new Uint8Array()));
    });
    upstream.on("message", (data: RawData) => {
      let frame: ServerFrame | null;
      try {
        frame = decodeFrame(Buffer.isBuffer(data) ? data : Buffer.from(data as ArrayBuffer));
      } catch {
        frame = null;
      }
      if (!frame) return;
      if (frame.errorCode !== undefined) {
        console.error(`[voice] upstream error ${frame.errorCode}`);
        return finish("voiceFailed");
      }
      if (frame.text !== undefined && frame.text !== text) {
        text = frame.text;
        if (!frame.last) send({ type: "partial", text });
      }
      if (frame.last) finish();
    });
    upstream.on("unexpected-response", (_req, res) => {
      console.error(`[voice] upstream rejected: ${res.statusCode} ${res.headers["x-tt-logid"] ?? ""}`);
      finish("voiceFailed");
    });
    upstream.on("error", (err) => {
      console.error("[voice] upstream", err.message);
      finish("voiceFailed");
    });
    upstream.on("close", () => finish(stopped ? undefined : "voiceFailed"));
  };

  const onMessage = (data: RawData, binary: boolean) => {
    if (done) return;
    if (binary) return sendAudio(Buffer.isBuffer(data) ? data : Buffer.from(data as ArrayBuffer));
    let message: { type?: string; organize?: unknown };
    try {
      message = JSON.parse(data.toString());
    } catch {
      return fail("badRequest");
    }
    if (message.type === "start" && !upstream) {
      open(message.organize === true);
    } else if (message.type === "stop") {
      stop();
    }
  };
  const early = take();
  client.on("message", onMessage);
  for (const [data, binary] of early) onMessage(data, binary);
  // 客户端断开：不再等结果，只记用量。
  client.on("close", () => {
    if (done) return;
    done = true;
    clearTimeout(finalTimer);
    void addUsage(pool, user.id, Math.ceil(audioBytes / BYTES_PER_SECOND)).catch(() => {});
    upstream?.close();
  });
}

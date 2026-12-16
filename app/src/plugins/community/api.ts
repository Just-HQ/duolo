// The community plugin's commands, for its window (docs/readmex-community.md): ReadmeX is reached by the plugin,
// which keeps the sign-in; the window only gets what it shows.
import type { PanelContext } from "../../ui";

/** `id` tells accounts apart; a `username` is freed when its account is renamed or deleted. */
export interface User { id: string; username: string; displayName: string | null; avatarUrl: string | null }
/** `community`: the slug of the community shown. `origin`: ReadmeX's site. `email`: the one last sent a sign-in
 *  code, to fill in. */
export interface Status { user: User | null; community: string; origin: string; email: string | null }
/** Signing in in the browser: ReadmeX's page, with GitHub or Google. */
export type Provider = "github" | "google";
/** `done`: the session is kept; `idle`: none was started, or it was cancelled. */
export interface BrowserState { state: "idle" | "waiting" | "done" | "failed"; error?: string }
export interface Room {
  room: { id: string; title: string | null };
  community: { slug: string; name: string | null; iconUrl: string | null; members: number | null; joined: boolean };
}
export interface Attachment { id: string; name: string; mime: string; kind: "image" | "file"; size: number }
/** One of ReadmeX's chat messages (its `ChatMessage`), with what the window uses. `kind` is `user`, `ai` or
 *  `system`; a deleted one comes back with `deleted` when looking for changes. */
export interface Message {
  id: string;
  seq: number;
  body: string;
  kind: string;
  author: string | null;
  authorName: string | null;
  authorAvatar: string | null;
  attachments: Attachment[];
  mine: boolean;
  deleted: boolean;
  replyTo: string | null;
  clientId: string | null;
  stickerId?: string | null;
  createdAt: string;
}
/** `cursor`: where the next look for new messages starts. */
export interface Page { messages: Message[]; hasMore: boolean; cursor: number | null; canPost: boolean; ai: boolean }
export interface Headline { id: string; title: string; source: string | null; url: string }

/** The pictures being loaded, one after another. */
let pictures: Promise<unknown> = Promise.resolve();

export function communityApi(ctx: PanelContext) {
  return {
    status: () => ctx.command<Status>("status"),
    /** ReadmeX mails a code when it has an account with that email; it answers the same either way. */
    sendCode: (email: string) => ctx.command<void>("sendCode", { email }),
    signInWithCode: (email: string, code: string) => ctx.command<Status>("signInWithCode", { email, code }),
    /** The browser sign-ins ReadmeX has set up. */
    providers: () => ctx.command<{ providers: Provider[] }>("providers").then((r) => r.providers),
    /** Starts a sign-in in the browser; `url` is ReadmeX's page to open, `flow` the sign-in's id. The plugin keeps
     *  the session once the browser comes back: `browserState` says when. */
    browserSignIn: (provider: Provider) => ctx.command<{ url: string; flow: number }>("browserSignIn", { provider }),
    browserState: () => ctx.command<BrowserState>("browserState"),
    /** Ends the sign-in in the browser (only `flow`, when given) and says what its state was: `done`, it had signed
     *  in already. */
    cancelSignIn: (flow?: number) => ctx.command<BrowserState>("cancelSignIn", flow === undefined ? {} : { flow }),
    signOut: () => ctx.command<Status>("signOut"),
    setCommunity: (community: string) => ctx.command<Status>("setCommunity", { community }),
    room: () => ctx.command<Room>("room"),
    /** `community`: the one the window shows, not whatever was saved since. */
    join: (community: string) => ctx.command<void>("join", { community }),
    latest: (room: string) => ctx.command<Page>("messages", { room }),
    after: (room: string, after: number) => ctx.command<Page>("messages", { room, after }),
    before: (room: string, before: number) => ctx.command<Page>("messages", { room, before }),
    /** `clientId` is the same for every try of one message, so a retry never sends it twice. */
    send: (room: string, body: string, clientId: string, replyTo: string | null) =>
      ctx.command<{ id: string; seq: number }>("send", { room, body, clientId, replyTo }),
    remove: (id: string) => ctx.command<void>("delete", { id }),
    read: (room: string, seq: number) => ctx.command<void>("read", { room, seq }),
    /** A `data:` address of the picture. It comes in parts (a plugin's answer is at most 1 MiB), one picture at a
     *  time: the plugin keeps only the last one it downloaded. Once `signal` aborts, no more parts are asked for. */
    image: (id: string, signal?: AbortSignal) => {
      const part = (n: number) => {
        if (signal?.aborted) return Promise.reject(new Error("no longer wanted"));
        return ctx.command<{ mime: string; parts: number; data: string }>("attachment", { id, part: n });
      };
      const load = async () => {
        const first = await part(0);
        const data = [first.data];
        for (let n = 1; n < first.parts; n++) data.push((await part(n)).data);
        return `data:${first.mime};base64,${data.join("")}`;
      };
      const loaded = pictures.then(load);
      pictures = loaded.catch(() => {});
      return loaded;
    },
    headlines: () => ctx.command<{ headlines: Headline[] }>("headlines").then((r) => r.headlines),
    /** In the user's browser (`url:open`). */
    open: (url: string) => ctx.call<void>("url/open", { url }),
  };
}
export type CommunityApi = ReturnType<typeof communityApi>;

/** A random id in ReadmeX's form (a UUID): `crypto.randomUUID` is newer than the WebKit of the oldest macOS Duolo
 *  runs on. */
export function newClientId(): string {
  const b = crypto.getRandomValues(new Uint8Array(16));
  b[6] = (b[6] & 0x0f) | 0x40;
  b[8] = (b[8] & 0x3f) | 0x80;
  const hex = Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

/** Messages by position, with `incoming` taken in: new ones added, changed ones replaced, deleted ones gone. */
export function merge(list: Message[], incoming: Message[]): Message[] {
  const byId = new Map(list.map((m) => [m.id, m]));
  for (const m of incoming) {
    if (m.deleted) byId.delete(m.id);
    else byId.set(m.id, m);
  }
  return [...byId.values()].sort((a, b) => a.seq - b.seq);
}

/** Text with its web addresses as links: `[text, url | null]` pieces. Only `https:` ones: those are what Duolo
 *  opens in the browser; any other stays text, to copy. */
export function linkify(text: string): Array<[string, string | null]> {
  const out: Array<[string, string | null]> = [];
  const re = /https:\/\/[^\s<>"'，。！？、）)\]]+/g;
  let at = 0;
  for (const match of text.matchAll(re)) {
    const start = match.index ?? 0;
    // A sentence's last dot or comma isn't part of the address.
    const url = match[0].replace(/[.,;:!?]+$/, "");
    if (start > at) out.push([text.slice(at, start), null]);
    out.push([url, url]);
    at = start + url.length;
  }
  if (at < text.length) out.push([text.slice(at), null]);
  return out;
}

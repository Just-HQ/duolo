import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { userEvent } from "@vitest/browser/context";
import { afterEach, expect, it } from "vitest";

import "../../styles.css";
import type { PanelContext } from "../../ui";
import type { Message, Status } from "./api";
import { CommunityPanel } from "./CommunityPanel";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root | null = null;

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  document.body.innerHTML = "";
});

const ROOM = "6a2277c9-5d28-46bd-b114-f5c71f0667d8";

function message(seq: number, body: string, extra: Partial<Message> = {}): Message {
  return {
    id: `00000000-0000-4000-8000-${String(seq).padStart(12, "0")}`, seq, body, kind: "user", author: "alex",
    authorName: "Alex", authorAvatar: null, attachments: [], mine: false, deleted: false, replyTo: null, clientId: null,
    createdAt: new Date(Date.now() - (10 - seq) * 60_000).toISOString(), ...extra,
  };
}

/** The plugin's side: a community with a few messages, signed in as `user` (joined) or as a guest. Records what
 *  was sent and opened; a sent message comes back on the next look for new ones. */
function plugin(user: Status["user"]) {
  const sent: Record<string, string>[] = [];
  const opened: string[] = [];
  let incoming: Message[] = [];
  const ctx: PanelContext = {
    plugin: "duolo.community",
    call: async (method: string, params: unknown) => {
      if (method === "url/open") opened.push((params as { url: string }).url);
      return undefined as never;
    },
    run: async () => undefined as never,
    command: async (name: string, args?: unknown) => {
      const a = (args ?? {}) as Record<string, string>;
      switch (name) {
        case "status":
          return { user, community: "duolo", origin: "https://readmex.ai" } as never;
        case "room":
          return {
            room: { id: ROOM, title: "Duolo" },
            community: { slug: "duolo", name: "Duolo", iconUrl: null, members: 3, joined: !!user },
          } as never;
        case "messages":
          if (a.after === undefined) {
            return {
              messages: [
                message(1, "Welcome to Duolo's community 👋"),
                message(2, "Docs are at https://github.com/OtterMind/duolo, have a look."),
                message(3, "@Readmex what's new today?", { author: "sam", authorName: "Sam" }),
                message(4, "Three things stood out today: a new open model, an agent SDK and a coding benchmark.", { kind: "ai", author: null, authorName: "Readmex", replyTo: message(3, "").id }),
              ],
              hasMore: false, cursor: 4, canPost: !!user, ai: true,
            } as never;
          }
          {
            const page = { messages: incoming, hasMore: false, cursor: 4 + incoming.length, canPost: !!user, ai: true };
            incoming = [];
            return page as never;
          }
        case "send":
          sent.push(a);
          incoming = [message(5, a.body, { mine: true, clientId: a.clientId, author: user?.username ?? "", authorName: user?.displayName ?? "" })];
          return { id: incoming[0].id, seq: 5 } as never;
        case "headlines":
          return { headlines: [
            { id: "1", title: "A new open model tops the coding charts", source: "TechRadar", url: "https://readmex.ai/story/a-new-open-model" },
            { id: "2", title: "Agents get a shared tool protocol", source: null, url: "https://readmex.ai/story/agents-protocol" },
          ] } as never;
        default:
          return undefined as never;
      }
    },
  };
  return { ctx, sent, opened };
}

async function show(ctx: PanelContext) {
  const host = document.body.appendChild(document.createElement("div"));
  host.className = "dock";
  host.style.cssText = "width: 380px; height: 640px; display: flex;";
  root = createRoot(host);
  await act(async () => root!.render(<CommunityPanel ctx={ctx} onDone={() => {}} />));
}

const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 50)));

it("lets a guest read the group and asks them to sign in to write", async () => {
  const { ctx, opened } = plugin(null);
  await show(ctx);
  await settle();
  expect(document.body.textContent).toContain("Welcome to Duolo's community");
  expect(document.querySelector(".community-tab-name")?.textContent).toBe("Duolo");
  // The AI's answer quotes what it answers.
  expect(document.querySelector(".is-ai .community-quote")?.textContent).toContain("Sam");
  expect(document.querySelector("textarea")).toBeNull();
  expect(document.querySelector(".community-gate")?.textContent).toContain("Sign in");
  // A link in a message opens in the browser.
  const link = [...document.querySelectorAll<HTMLButtonElement>(".community-text .community-link")][0];
  await userEvent.click(link);
  expect(opened).toEqual(["https://github.com/OtterMind/duolo"]);

  await userEvent.click(document.querySelector<HTMLButtonElement>(".community-gate .btn")!);
  expect(document.querySelector(".community-signin")).not.toBeNull();
});

it("sends a message once and shows it when ReadmeX has it", async () => {
  const { ctx, sent } = plugin({ username: "me", displayName: "Me", avatarUrl: null });
  await show(ctx);
  await settle();
  const input = document.querySelector("textarea")!;
  await userEvent.type(input, "Hello from Duolo{Enter}");
  await settle();
  expect(sent).toHaveLength(1);
  expect(sent[0]).toMatchObject({ room: ROOM, body: "Hello from Duolo", replyTo: null });
  expect(sent[0].clientId).toMatch(/^[0-9a-f-]{36}$/);
  expect(input.value).toBe("");
  expect(document.querySelector(".is-pending")).toBeNull();
  expect([...document.querySelectorAll(".community-msg.mine")].map((m) => m.textContent)).toEqual([
    expect.stringContaining("Hello from Duolo"),
  ]);
});

it("lists the AI headlines and opens one on ReadmeX", async () => {
  const { ctx, opened } = plugin(null);
  await show(ctx);
  await userEvent.click(document.querySelectorAll<HTMLButtonElement>(".community-tabs button")[1]);
  await settle();
  const items = document.querySelectorAll<HTMLButtonElement>(".community-news-item");
  expect(items).toHaveLength(2);
  await userEvent.click(items[0]);
  expect(opened).toEqual(["https://readmex.ai/story/a-new-open-model"]);
});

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
 *  was sent, read and opened; a sent message comes back on the next look for new ones. `on` changes how a command
 *  answers, for a test. */
function plugin(user: Status["user"], on: Record<string, (args: Record<string, unknown>) => unknown> = {}) {
  const sent: Record<string, string>[] = [];
  const read: number[] = [];
  const opened: string[] = [];
  const state = { user, community: "duolo", incoming: [] as Message[], latest: [] as Message[] };
  state.latest = [
    message(1, "Welcome to Duolo's community 👋"),
    message(2, "Docs are at https://github.com/OtterMind/duolo, have a look."),
    message(3, "@Readmex what's new today?", { author: "sam", authorName: "Sam" }),
    message(4, "Three things stood out today: a new open model, an agent SDK and a coding benchmark.", { kind: "ai", author: null, authorName: "Readmex", replyTo: message(3, "").id }),
  ];
  const status = () => ({ user: state.user, community: state.community, origin: "https://readmex.ai" });
  const answer = async (name: string, a: Record<string, unknown>): Promise<unknown> => {
    switch (name) {
      case "status":
        return status();
      case "signIn":
        state.user = { username: String(a.email).split("@")[0], displayName: null, avatarUrl: null };
        return status();
      case "signOut":
        state.user = null;
        return status();
      case "setCommunity":
        state.community = String(a.community);
        return status();
      case "room": {
        const name = state.community[0].toUpperCase() + state.community.slice(1);
        return {
          room: { id: ROOM, title: name },
          community: { slug: state.community, name, iconUrl: null, members: 3, joined: !!state.user },
        };
      }
      case "messages": {
        if (a.after === undefined) {
          const last = state.latest[state.latest.length - 1]?.seq ?? 0;
          return { messages: state.latest, hasMore: false, cursor: last, canPost: !!state.user, ai: true };
        }
        const page = { messages: state.incoming, hasMore: false, cursor: Number(a.after) + state.incoming.length, canPost: !!state.user, ai: true };
        state.incoming = [];
        return page;
      }
      case "send":
        sent.push(a as Record<string, string>);
        state.incoming = [message(5, String(a.body), { mine: true, clientId: String(a.clientId), author: state.user?.username ?? "", authorName: state.user?.displayName ?? "" })];
        return { id: state.incoming[0].id, seq: 5 };
      case "read":
        read.push(Number(a.seq));
        return null;
      case "headlines":
        return { headlines: [
          { id: "1", title: "A new open model tops the coding charts", source: "TechRadar", url: "https://readmex.ai/story/a-new-open-model" },
          { id: "2", title: "Agents get a shared tool protocol", source: null, url: "https://readmex.ai/story/agents-protocol" },
        ] };
      default:
        return undefined;
    }
  };
  const ctx: PanelContext = {
    plugin: "duolo.community",
    call: async (method: string, params: unknown) => {
      if (method === "url/open") opened.push((params as { url: string }).url);
      return undefined as never;
    },
    run: async () => undefined as never,
    command: async (name: string, args?: unknown) => {
      const a = (args ?? {}) as Record<string, unknown>;
      return ((await on[name]?.(a)) ?? (await answer(name, a))) as never;
    },
  };
  return { ctx, sent, read, opened, state };
}

/** What the plugin answers when ReadmeX no longer knows the session. */
const signedOut = { code: "plain", message: "Your ReadmeX sign-in has ended. Sign in again." };

async function show(ctx: PanelContext) {
  const host = document.body.appendChild(document.createElement("div"));
  host.className = "dock";
  host.style.cssText = "width: 380px; height: 640px; display: flex;";
  root = createRoot(host);
  await act(async () => root!.render(<CommunityPanel ctx={ctx} onDone={() => {}} />));
  // The panel opens on the tab it showed last, in an earlier test too.
  const chat = document.querySelector<HTMLButtonElement>(".community-tabs button")!;
  if (chat.getAttribute("aria-selected") !== "true") await userEvent.click(chat);
}

const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 50)));
const $ = <T extends Element = HTMLElement>(selector: string) => document.querySelector<T>(selector);
const buttons = (selector: string) => [...document.querySelectorAll<HTMLButtonElement>(selector)];
/** Looks for new messages now, as when the window comes back to the front. */
const lookNow = async () => {
  await act(async () => document.dispatchEvent(new Event("visibilitychange")));
  await settle();
};
const openSettings = () => userEvent.click(buttons(".community-head-actions button").find((b) => b.getAttribute("aria-expanded") !== null)!);
async function signIn(email: string) {
  await userEvent.click(buttons(".community-settings .btn").find((b) => b.textContent === "Sign in") ?? $<HTMLButtonElement>(".community-gate .btn")!);
  await userEvent.type($("input[type=email]")!, email);
  await userEvent.type($("input[type=password]")!, "secret");
  await userEvent.click($<HTMLButtonElement>(".community-signin button[type=submit]")!);
  await settle();
}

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

it("keeps a draft and an unsent message to their account", async () => {
  const fake = plugin({ username: "alice", displayName: "Alice", avatarUrl: null }, {
    send: () => Promise.reject({ code: "plain", message: "ReadmeX couldn't do that" }),
  });
  await show(fake.ctx);
  await settle();
  await userEvent.type($("textarea")!, "Not ready yet{Enter}");
  await settle();
  expect($(".community-msg.is-failed")?.textContent).toContain("Not ready yet");
  await userEvent.type($("textarea")!, "Alice's private draft");

  // To the headlines and back: the failed one is still there to try again, and the draft.
  await userEvent.click(buttons(".community-tabs button")[1]);
  await settle();
  await userEvent.click(buttons(".community-tabs button")[0]);
  await settle();
  expect($(".community-msg.is-failed")?.textContent).toContain("Not ready yet");
  expect($<HTMLTextAreaElement>("textarea")!.value).toBe("Alice's private draft");

  // Alice signs out and Bob in: none of it is his.
  await openSettings();
  await userEvent.click(buttons(".community-settings .btn").find((b) => b.textContent === "Sign out")!);
  await settle();
  expect($(".community-gate")).not.toBeNull();
  await signIn("bob@example.com");
  expect($<HTMLTextAreaElement>("textarea")!.value).toBe("");
  expect($(".community-msg.is-pending")).toBeNull();
});

it("shows the sign-in again when the session ends while looking for messages", async () => {
  const fake = plugin({ username: "bob", displayName: "Bob", avatarUrl: null });
  await show(fake.ctx);
  await settle();
  expect($("textarea")).not.toBeNull();
  // ReadmeX forgot the session: the plugin dropped it and says so once; as a guest, reading works again.
  fake.state.user = null;
  let told = false;
  fake.ctx.command = ((orig) => async (name: string, args?: unknown) => {
    if (name === "messages" && !told) {
      told = true;
      throw signedOut;
    }
    return orig(name, args);
  })(fake.ctx.command) as PanelContext["command"];
  await lookNow();
  await settle();
  expect($("textarea")).toBeNull();
  expect($(".community-gate")?.textContent).toContain("Sign in");
});

it("reads new messages only once the list is back at the bottom", async () => {
  const fake = plugin({ username: "bob", displayName: "Bob", avatarUrl: null });
  fake.state.latest = Array.from({ length: 40 }, (_, i) => message(i + 1, `Message ${i + 1}`, { author: `u${i}` }));
  await show(fake.ctx);
  await settle();
  expect(fake.read).toEqual([40]);
  const list = $(".community-list")!;
  list.scrollTop = 0;
  await act(async () => list.dispatchEvent(new Event("scroll")));
  fake.state.incoming = [message(41, "While you were reading")];
  await lookNow();
  expect(document.body.textContent).toContain("While you were reading");
  expect(fake.read).toEqual([40]);
  list.scrollTop = list.scrollHeight;
  await act(async () => list.dispatchEvent(new Event("scroll")));
  await settle();
  expect(fake.read).toEqual([40, 41]);
});

it("names the community shown, not one it moved away from", async () => {
  let release = () => {};
  const late = new Promise<void>((resolve) => (release = resolve));
  const fake = plugin(null, {
    // The first community's messages come late.
    messages: async (a) => (a.after === undefined && fake.state.community === "duolo" ? late.then(() => undefined) : undefined),
  });
  await show(fake.ctx);
  await settle();
  await openSettings();
  const input = $<HTMLInputElement>(".community-settings input")!;
  await userEvent.clear(input);
  await userEvent.type(input, "agents{Enter}");
  await settle();
  expect($(".community-tab-name")?.textContent).toBe("Agents");
  await act(async () => release());
  await settle();
  expect($(".community-tab-name")?.textContent).toBe("Agents");
});

it("shows the sign-in again when marking read finds the session ended", async () => {
  const fake = plugin({ username: "bob", displayName: "Bob", avatarUrl: null }, {
    read: () => {
      fake.state.user = null;
      throw signedOut;
    },
  });
  await show(fake.ctx);
  await settle();
  await settle();
  expect($("textarea")).toBeNull();
  expect($(".community-gate")?.textContent).toContain("Sign in");
});

it("keeps a sign-in being answered while the headlines show", async () => {
  let release = () => {};
  const answered = new Promise<void>((resolve) => (release = resolve));
  const fake = plugin(null, { signIn: () => answered.then(() => undefined) });
  await show(fake.ctx);
  await settle();
  await signIn("bob@example.com");
  await userEvent.click(buttons(".community-tabs button")[1]);
  await settle();
  await userEvent.click(buttons(".community-tabs button")[0]);
  await settle();
  // Back to the form: still waiting, and it can't be cancelled or sent again.
  expect(buttons(".community-signin .btn").every((b) => b.disabled)).toBe(true);
  await act(async () => release());
  await settle();
  expect($("textarea")).not.toBeNull();
});

it("drops a message sent once ReadmeX has it, even off the latest page", async () => {
  const fake = plugin({ username: "bob", displayName: "Bob", avatarUrl: null }, {
    // ReadmeX has it at 5; it isn't looked for before the panel moves away.
    send: (a) => {
      fake.sent.push(a as Record<string, string>);
      return { id: message(5, "").id, seq: 5 };
    },
  });
  await show(fake.ctx);
  await settle();
  await userEvent.type($("textarea")!, "Hello{Enter}");
  await settle();
  await userEvent.click(buttons(".community-tabs button")[1]);
  await settle();
  // Many more came meanwhile: the latest page starts after it.
  fake.state.latest = Array.from({ length: 5 }, (_, i) => message(i + 6, `Later ${i + 6}`));
  await userEvent.click(buttons(".community-tabs button")[0]);
  await settle();
  expect($(".community-msg.is-pending")).toBeNull();
});

it("stops loading pictures nobody can see", async () => {
  const asked: number[] = [];
  const picture = (seq: number) =>
    message(seq, "", { attachments: [{ id: `00000000-0000-4000-9000-${String(seq).padStart(12, "0")}`, name: "a.png", mime: "image/png", kind: "image", size: 9 }] });
  const fake = plugin(null, {
    attachment: async (a) => {
      asked.push(Number(a.part));
      await new Promise((resolve) => setTimeout(resolve, 30));
      return { mime: "image/png", parts: 3, data: "" };
    },
  });
  fake.state.latest = [picture(1), picture(2), picture(3)];
  await show(fake.ctx);
  await act(async () => new Promise((resolve) => setTimeout(resolve, 10)));
  act(() => root?.unmount());
  root = null;
  await act(async () => new Promise((resolve) => setTimeout(resolve, 200)));
  // The part being asked for when the panel closed, and nothing after it.
  expect(asked).toEqual([0]);
});

it("ignores who was signed in by the time a closed panel hears", async () => {
  let release = () => {};
  const late = new Promise<void>((resolve) => (release = resolve));
  const first = plugin({ username: "bob", displayName: "Bob", avatarUrl: null }, { status: () => late.then(() => undefined) });
  await show(first.ctx);
  act(() => root?.unmount());
  root = null;
  document.body.innerHTML = "";
  const second = plugin({ username: "alice", displayName: "Alice", avatarUrl: null });
  await show(second.ctx);
  await settle();
  await userEvent.type($("textarea")!, "Alice's draft");
  await act(async () => release());
  await settle();
  await userEvent.click(buttons(".community-tabs button")[1]);
  await settle();
  await userEvent.click(buttons(".community-tabs button")[0]);
  await settle();
  expect($<HTMLTextAreaElement>("textarea")!.value).toBe("Alice's draft");
});

it("reads what came while the window was behind once it is in front", async () => {
  const fake = plugin({ username: "bob", displayName: "Bob", avatarUrl: null });
  let hidden = false;
  Object.defineProperty(document, "hidden", { configurable: true, get: () => hidden });
  try {
    await show(fake.ctx);
    await settle();
    expect(fake.read).toEqual([4]);
    // One more look is on its way when the window goes behind; it brings a message.
    fake.state.incoming = [message(5, "While away")];
    await act(async () => {
      document.dispatchEvent(new Event("visibilitychange"));
      hidden = true;
    });
    await settle();
    expect(document.body.textContent).toContain("While away");
    expect(fake.read).toEqual([4]);
    hidden = false;
    await lookNow();
    expect(fake.read).toEqual([4, 5]);
  } finally {
    delete (document as { hidden?: boolean }).hidden;
  }
});

it("keeps a message that failed when the session ended, for the same account", async () => {
  const fake = plugin({ username: "bob", displayName: "Bob", avatarUrl: null }, {
    send: () => {
      fake.state.user = null;
      throw signedOut;
    },
  });
  await show(fake.ctx);
  await settle();
  await userEvent.type($("textarea")!, "Still mine{Enter}");
  await settle();
  expect($(".community-gate")).not.toBeNull();
  await signIn("bob@example.com");
  expect($(".community-msg.is-failed")?.textContent).toContain("Still mine");
});

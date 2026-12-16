import { expect, it } from "vitest";
import { linkify, merge, newClientId, type Message } from "./api";

const message = (id: string, seq: number, extra: Partial<Message> = {}): Message => ({
  id, seq, body: id, kind: "user", author: "a", authorName: "A", authorAvatar: null, attachments: [], mine: false,
  deleted: false, replyTo: null, clientId: null, createdAt: "2026-12-15T00:00:00Z", ...extra,
});

it("takes new, changed and deleted messages in, by position", () => {
  const list = [message("a", 1), message("b", 2)];
  const next = merge(list, [message("c", 4), message("b", 2, { body: "edited" }), message("a", 3, { deleted: true })]);
  expect(next.map((m) => [m.id, m.body])).toEqual([["b", "edited"], ["c", "c"]]);
  expect(merge(next, [message("z", 0)])[0].id).toBe("z");
});

it("finds web addresses in a message, without the sentence's punctuation", () => {
  expect(linkify("see https://readmex.ai/c/duolo. thanks")).toEqual([
    ["see ", null],
    ["https://readmex.ai/c/duolo", "https://readmex.ai/c/duolo"],
    [". thanks", null],
  ]);
  expect(linkify("看这里https://a.com/x，好")).toEqual([["看这里", null], ["https://a.com/x", "https://a.com/x"], ["，好", null]]);
  expect(linkify("no links")).toEqual([["no links", null]]);
  expect(linkify("javascript:alert(1)")).toEqual([["javascript:alert(1)", null]]);
  // Duolo opens only https addresses: a plain http one stays text.
  expect(linkify("old site http://a.com/x")).toEqual([["old site http://a.com/x", null]]);
});

it("makes ids ReadmeX takes", () => {
  const id = newClientId();
  expect(id).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
  expect(newClientId()).not.toBe(id);
});

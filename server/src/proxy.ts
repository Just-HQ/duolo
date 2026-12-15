// Outside services this server can't reach directly, through an HTTP proxy: from mainland China, Google (signing in, and
// FCM's tokens) and at times GitHub. `OUTBOUND_PROXY` is the proxy, `OUTBOUND_PROXY_DOMAINS` the domains that go through
// it (each with its subdomains); everything else, the database and the relay among it, goes directly.
//
// better-auth fetches with the global `fetch`, which has no proxy of its own for some hosts only, so the global `fetch`
// is wrapped: a request to one of the domains goes through undici's own `fetch` with a `ProxyAgent` (one undici, not
// Node's built-in one with this package's dispatcher, whose versions needn't agree).

import { fetch as undiciFetch, ProxyAgent } from "undici";

/** Whether `host` is one of `domains` or under one. */
export function proxied(host: string, domains: string[]) {
  const name = host.toLowerCase().replace(/\.$/, "");
  return domains.some((d) => name === d || name.endsWith(`.${d}`));
}

/** Sends requests to `domains` through `proxy` from now on; nothing when `proxy` is empty. */
export function useOutboundProxy(proxy: string, domains: string[]) {
  if (!proxy || domains.length === 0) return;
  const agent = new ProxyAgent(proxy);
  const direct = globalThis.fetch;
  globalThis.fetch = async (input, init) => {
    const url = new URL(input instanceof Request ? input.url : input);
    if (!proxied(url.hostname, domains)) return direct(input, init);
    if (input instanceof Request) {
      const body = input.method === "GET" || input.method === "HEAD" ? undefined : await input.arrayBuffer();
      init = { method: input.method, headers: input.headers, body, redirect: input.redirect, signal: input.signal, ...init };
    }
    return (await undiciFetch(url, { ...(init as object), dispatcher: agent })) as unknown as Response;
  };
}

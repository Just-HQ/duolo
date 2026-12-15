// The outbound proxy: requests to the listed domains go through it, others directly (against a proxy on this machine).

import { createServer, type Server } from "node:http";
import { connect, type AddressInfo } from "node:net";

import { afterAll, beforeAll, describe, expect, it } from "vitest";

import { proxied, useOutboundProxy } from "../src/proxy.js";

const listen = (server: Server) =>
  new Promise<number>((resolve) => server.listen(0, "127.0.0.1", () => resolve((server.address() as AddressInfo).port)));

describe("outbound proxy", () => {
  const tunnels: string[] = [];
  const target = createServer((req, res) => {
    let body = "";
    req.on("data", (chunk) => (body += chunk));
    req.on("end", () => res.end(JSON.stringify({ method: req.method, body })));
  });
  // A CONNECT proxy, as undici's `ProxyAgent` uses.
  const proxy = createServer();
  proxy.on("connect", (req, socket, head) => {
    tunnels.push(req.url!);
    const [, port] = req.url!.split(":");
    const upstream = connect(Number(port), "127.0.0.1", () => {
      socket.write("HTTP/1.1 200 Connection Established\r\n\r\n");
      upstream.write(head);
      upstream.pipe(socket).pipe(upstream);
    });
  });
  let port = 0;
  const direct = globalThis.fetch;

  beforeAll(async () => {
    port = await listen(target);
    useOutboundProxy(`http://127.0.0.1:${await listen(proxy)}`, ["localhost"]);
  });
  afterAll(() => {
    globalThis.fetch = direct;
    target.close();
    proxy.close();
  });

  it("matches a domain and its subdomains only", () => {
    expect(proxied("googleapis.com", ["googleapis.com"])).toBe(true);
    expect(proxied("oauth2.GoogleAPIs.com.", ["googleapis.com"])).toBe(true);
    expect(proxied("notgoogleapis.com", ["googleapis.com"])).toBe(false);
  });

  it("sends the listed domains through the proxy, and the rest directly", async () => {
    const res = await fetch(`http://localhost:${port}/token`, { method: "POST", body: "code=1" });
    expect(await res.json()).toEqual({ method: "POST", body: "code=1" });
    expect(tunnels).toEqual([`localhost:${port}`]);

    const request = new Request(`http://localhost:${port}/again`, { method: "PUT", body: "x" });
    expect(await (await fetch(request)).json()).toEqual({ method: "PUT", body: "x" });
    expect(tunnels).toHaveLength(2);

    expect(await (await fetch(`http://127.0.0.1:${port}/`)).json()).toEqual({ method: "GET", body: "" });
    expect(tunnels).toHaveLength(2);
  });
});

// A loopback provider for exercising the real Pi session and streaming code without credentials.
import { createServer } from "node:http";

export default async function (pi) {
  const server = createServer((request, response) => {
    request.resume();
    response.writeHead(200, { "Content-Type": "text/event-stream" });
    for (const part of ["Local ", "reply.", null]) {
      const delta = part ? { role: "assistant", content: part } : {};
      const chunk = {
        id: "local", object: "chat.completion.chunk", created: 1750000000, model: "example",
        choices: [{ index: 0, delta, finish_reason: part ? null : "stop" }],
      };
      response.write("data: " + JSON.stringify(chunk) + "\n\n");
    }
    response.end("data: [DONE]\n\n");
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  server.unref();
  pi.registerProvider("duolo-local", {
    name: "Duolo local", baseUrl: "http://127.0.0.1:" + server.address().port + "/v1",
    apiKey: "local-test", api: "openai-completions",
    models: [{
      type: "chat", id: "example", name: "Example", reasoning: false, input: ["text"],
      cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 }, contextWindow: 128000, maxTokens: 8192,
    }],
  });
}

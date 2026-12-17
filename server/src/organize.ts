// Optional cleanup receives only the current transcript.
export interface OrganizeConfig {
  /** OpenAI 兼容接口的地址，到 `/v1` 为止，例如 `https://ark.cn-beijing.volces.com/api/v3`。 */
  baseUrl: string;
  /** 地址、密钥、模型有一个为空就不整理，客户端拿到的就是原话。 */
  apiKey: string;
  model: string;
  /** 最多等多久，超时就用原话。 */
  timeoutMs: number;
}

export interface OrganizeInput {
  text: string;
}

const SYSTEM = `You clean up voice transcripts. The user message contains what a developer said to a coding agent, from speech recognition; \
it may contain filler words, repetitions, self-corrections or recognition errors.
Rewrite it as text that can be sent to the coding agent directly:
- remove filler words, hesitations and repetitions;
- when the user corrects themselves ("no, I mean ..."), keep only the final version;
- write spoken symbols as symbols in code names and paths (点/dot -> ".", 下划线/underscore -> "_", 斜杠/slash -> "/");
- keep technical terms in the language the user said them in; put a space between Chinese and English words;
- if the user lists several separate points, write them as a numbered list; otherwise keep one short paragraph;
- if the user is answering the agent's latest question, keep it a short, direct answer;
- do not add requirements the user did not state, do not guess what "this" or "that" refers to, and do not answer or explain;
- write in the same language the user spoke;
- output only the rewritten text, without quotes or prefixes.`;

/** 整理；没配置、超时、出错或结果为空时返回 undefined（用原话）。 */
export async function organize(config: OrganizeConfig, input: OrganizeInput): Promise<string | undefined> {
  if (!config.baseUrl || !config.apiKey || !config.model || !input.text.trim()) return undefined;
  try {
    const res = await fetch(`${config.baseUrl.replace(/\/+$/, "")}/chat/completions`, {
      method: "POST",
      headers: { "content-type": "application/json", authorization: `Bearer ${config.apiKey}` },
      body: JSON.stringify({
        model: config.model,
        temperature: 0,
        max_tokens: Math.max(256, input.text.length * 3),
        messages: [
          { role: "system", content: SYSTEM },
          { role: "user", content: input.text },
        ],
      }),
      signal: AbortSignal.timeout(config.timeoutMs),
    });
    if (!res.ok) {
      console.error(`[voice] organize failed: ${res.status}`);
      return undefined;
    }
    const body = (await res.json()) as { choices?: { message?: { content?: string } }[] };
    const out = body.choices?.[0]?.message?.content?.trim();
    return out ? out : undefined;
  } catch (err) {
    console.error("[voice] organize", (err as Error).message);
    return undefined;
  }
}

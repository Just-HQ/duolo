import { act } from "react";
import { createRoot } from "react-dom/client";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { userEvent } from "@vitest/browser/context";
import { afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";
import { api, type Agent, type Task, type TaskEvent } from "../lib/api";
import { parkFocusOffInput } from "../lib/focus";
import { isMac } from "../lib/platform";
import { disposeTask, mount, terminalFor } from "../lib/terminals";
import { endPreview, previewTheme } from "../lib/theme";
import type { Voice } from "../lib/voice";
import { ChatView } from "./ChatView";
import { TaskContext } from "./TaskContext";
import "../styles.css";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const agent = { id: 1, status: "idle", kind: "toy", name: "Test" } as Agent;
const task = { id: 7, inPlace: true, agents: [agent] } as unknown as Task;
const voice = { phase: { kind: "idle" }, ready: false } as Voice;
const bot = { plans: [], tasks: [], ask: null, projects: 1, onOpenTask: vi.fn() };
const sample = `sequenceDiagram
    autonumber
    participant A as 录音笔盒端
    participant B as 角色纠正任务
    A->>B: 合并录音和转写
    Note over A,B: transStatus=2<br/>roleCorrStatus=0
    loop 定时扫描
        alt 存在员工
            B-->>A: 确认员工
        else 没有声纹
            B->>B: 等待建档
        end
    end`;
const wideSequence = `sequenceDiagram
    autonumber
    actor U as 录音用户
    participant A as 录音笔盒端
    participant B as 角色纠正任务
    participant DB as 录音数据库
    participant E as 员工服务
    participant V as 声纹识别服务
    participant M as 管理后台/小程序
    U->>A: 上传录音
    A->>B: 合并录音和转写
    B->>DB: 保存转写结果
    Note over B,DB: transStatus=2<br/>roleCorrStatus=0
    loop 定时扫描
        B->>DB: 查询待纠正记录
        DB-->>B: 返回录音和转写
        B->>E: 查询员工
        alt 存在员工
            B->>V: 查询声纹
            alt 已有声纹
                V-->>B: 返回匹配结果
                B->>B: 纠正说话人角色
                B->>DB: 更新纠正状态
                B-->>M: 展示纠正后的转写
            else 没有声纹
                B->>B: 等待建档
                B-->>M: 提醒录入声纹
            end
        else 不存在员工
            B-->>A: 等待员工信息
        end
    end
    M-->>U: 返回处理结果`;
const fence = (body: string) => ["```mermaid", body, "```"].join("\n");
const answer = "这里是回答中间的中文文字，试着选择其中一部分。\n\n**后面的内容**";
const message = (text: string, seq = 1): TaskEvent => ({ task: 7, seq, at: 0, type: "message", speaker: "agent", agent: 1, text });
let root: ReturnType<typeof createRoot>;

const shortcut = isMac ? "{Meta>}c{/Meta}" : "{Control>}c{/Control}";
const copied: string[] = [];

/** Capture the selection at native copy time without modifying the system clipboard. */
function captureCopy(event: ClipboardEvent) {
  event.preventDefault();
  if (!event.isTrusted) return;
  const target = event.target;
  copied.push(target instanceof HTMLTextAreaElement ? target.value.slice(target.selectionStart, target.selectionEnd) : String(getSelection()));
}

beforeAll(() => {
  if (isMac) parkFocusOffInput();
});
beforeEach(() => {
  copied.length = 0;
  document.addEventListener("copy", captureCopy, true);
  mockIPC(() => undefined, { shouldMockEvents: true });
  vi.spyOn(api, "taskEvents").mockResolvedValue([]);
  const host = document.body.appendChild(document.createElement("div"));
  host.className = isMac ? "mac" : "pc";
  root = createRoot(host);
});

afterEach(async () => {
  document.removeEventListener("copy", captureCopy, true);
  await act(async () => root.unmount());
  endPreview();
  clearMocks();
  vi.restoreAllMocks();
  document.body.innerHTML = "";
});

/** Mount or update the real timeline, including the composer and optional streaming reply. */
async function render(dispatch: boolean, text?: string) {
  const draft = text ? { text, thinking: false, tool: null, target: null } : null;
  await act(async () => root.render(
    <TaskContext task={task}>
      <div className="task-body" style={{ height: 680, width: 1080 }}>
        <div className="task-main">
          <ChatView task={task} agent={{ ...agent, draft }} bot={dispatch ? bot : undefined} voice={voice} setVoiceTarget={() => {}} onError={vi.fn()} />
        </div>
      </div>
    </TaskContext>,
  ));
}

/** Focus the composer, then drag across the middle of a completed Chinese reply. */
async function selectReply() {
  const input = document.querySelector("textarea")!;
  const paragraph = document.querySelector(".chat-agent .md p")!;
  paragraph.scrollIntoView({ block: "center" });
  await userEvent.click(input);
  expect(document.activeElement).toBe(input);
  await userEvent.dragAndDrop(paragraph, paragraph, { sourcePosition: { x: 43, y: 11 }, targetPosition: { x: 169, y: 11 } });
  const selected = String(getSelection());
  expect(selected).toContain("中间");
  expect(selected).not.toBe(paragraph.textContent);
  expect(document.activeElement).toBe(document.body);
  return selected;
}

it.each([true, false])("keeps a mouse selection through modifiers and native copy (bot: %s)", async (dispatch) => {
  vi.mocked(api.taskEvents).mockResolvedValue([message(answer)]);
  await render(dispatch);
  const selected = await selectReply();
  for (const key of ["Meta", "Control", "Shift", "Alt"]) {
    await userEvent.keyboard(`{${key}>}`);
    expect(document.activeElement).toBe(document.body);
    expect(String(getSelection())).toBe(selected);
    await userEvent.keyboard(`{/${key}}`);
    expect(String(getSelection())).toBe(selected);
  }
  await userEvent.keyboard(shortcut);
  expect(copied).toEqual([selected]);
  expect(document.activeElement).toBe(document.body);
  expect(String(getSelection())).toBe(selected);

  if (isMac) {
    getSelection()?.removeAllRanges();
    await act(async () => userEvent.keyboard("x"));
    expect(document.activeElement).toBe(document.querySelector("textarea"));
  }
});

it.runIf(isMac)("leaves Control+C to macOS without issuing a copy command", async () => {
  vi.mocked(api.taskEvents).mockResolvedValue([message(answer)]);
  await render(true);
  await selectReply();
  const keydown = vi.fn<(event: KeyboardEvent) => void>();
  window.addEventListener("keydown", keydown);
  try {
    await userEvent.keyboard("{Control>}c{/Control}");
    expect(keydown).toHaveBeenCalledWith(expect.objectContaining({ code: "KeyC", defaultPrevented: false }));
    expect(copied).toEqual([]);
  } finally {
    window.removeEventListener("keydown", keydown);
  }
});

it("copies selections in the composer and in ordinary code blocks", async () => {
  const code = "const message = 'sample text';";
  vi.mocked(api.taskEvents).mockResolvedValue([message(["```ts", code, "```"].join("\n"))]);
  await render(false);
  const input = document.querySelector("textarea")!;
  const block = document.querySelector("pre code.language-ts")!;
  expect(document.querySelector(".md button")).toBeNull();
  expect(block.textContent?.trim()).toBe(code);
  await act(async () => userEvent.fill(input, "draft text"));
  input.setSelectionRange(0, 5);
  await userEvent.keyboard(shortcut);
  expect(document.activeElement).toBe(input);
  await userEvent.dragAndDrop(block, block, { sourcePosition: { x: 8, y: 6 }, targetPosition: { x: 120, y: 6 } });
  const selected = String(getSelection());
  expect(selected).toContain("message");
  await userEvent.keyboard(shortcut);
  expect(copied).toEqual(["draft", selected]);
});

it("keeps Ctrl+C available for a terminal interrupt", async () => {
  const ref = { task: 14, agent: 0 };
  const write = vi.spyOn(api, "write").mockResolvedValue(undefined);
  const unmount = mount(ref, document.body.appendChild(document.createElement("div")));
  try {
    terminalFor(ref)!.term.focus();
    await userEvent.keyboard("{Control>}c{/Control}");
    expect(write).toHaveBeenCalledWith(ref, "\x03");
  } finally {
    unmount();
    disposeTask(ref.task);
  }
});

/** Read the static SVG image without inserting untrusted markup into the test page. */
function svg(image: HTMLImageElement) {
  expect(image.src).toMatch(/^data:image\/svg\+xml/);
  return new DOMParser().parseFromString(decodeURIComponent(image.src.split(",")[1]), "image/svg+xml");
}

it("opens three wide diagrams together and copies text between them in an earlier bot reply", async () => {
  const diagrams = ["上传录音", "同步录音", "提交录音"].map(label => fence(wideSequence.replace("上传录音", label)));
  vi.mocked(api.taskEvents).mockResolvedValue([
    message([diagrams[0], answer, diagrams[1], diagrams[2]].join("\n\n")),
    { task: 7, seq: 2, at: 0, type: "conversation_started" },
    message("Latest reply", 3),
  ]);
  await render(true);
  await act(async () => document.querySelector<HTMLButtonElement>(".chat-earlier")!.click());
  await act(vi.dynamicImportSettled);
  await vi.waitFor(() => expect(document.images).toHaveLength(3), { timeout: 3000 });
  for (const image of document.images) {
    await image.decode();
    const doc = svg(image);
    expect(doc.querySelectorAll(".participant")).toHaveLength(7);
    expect(doc.querySelectorAll(".sequenceNumber")).toHaveLength(15);
    for (const label of ["管理后台/小程序", "已有声纹", "没有声纹", "纠正说话人角色", "返回处理结果"]) {
      expect(doc.documentElement.textContent).toContain(label);
    }
    const pane = image.parentElement!;
    expect(image.clientWidth).toBe(image.naturalWidth);
    expect(image.clientWidth).toBeGreaterThan(pane.clientWidth);
    expect(image.clientHeight).toBeGreaterThan(pane.clientHeight);
    pane.scrollTo(pane.scrollWidth, pane.scrollHeight);
    expect(pane.scrollLeft + pane.clientWidth).toBe(pane.scrollWidth);
    expect(pane.scrollTop + pane.clientHeight).toBe(pane.scrollHeight);
  }
  const selected = await selectReply();
  await userEvent.keyboard(shortcut);
  expect(copied).toEqual([selected]);
  expect(String(getSelection())).toBe(selected);
  expect(document.activeElement).toBe(document.body);
});

it("switches one diagram to selectable code and returns to the same preview while streaming", async () => {
  const draft = [fence(wideSequence), fence(sample)].join("\n\n");
  await render(true, draft);
  await vi.waitFor(() => expect(document.images).toHaveLength(2), { timeout: 3000 });
  const [first, second] = document.querySelectorAll(".md-sequence");
  const [code, preview] = first.querySelectorAll("button");
  const image = first.querySelector("img")!;
  await image.decode();
  const pane = image.parentElement!;
  pane.scrollTo(180, 100);
  expect(preview.getAttribute("aria-pressed")).toBe("true");
  await act(async () => userEvent.click(code));
  expect(code.getAttribute("aria-pressed")).toBe("true");
  expect(image.getClientRects()).toHaveLength(0);
  expect(second.querySelector("img")!.clientWidth).toBeGreaterThan(0);
  await render(true, draft + "\n\nMore text");
  const source = first.querySelector("pre code.language-mermaid")!;
  expect(source.textContent?.trim()).toBe(wideSequence);
  const block = source.parentElement!;
  block.scrollIntoView({ block: "start" });
  await userEvent.dragAndDrop(block, block, { sourcePosition: { x: 14, y: 20 }, targetPosition: { x: 130, y: 20 } });
  const selected = String(getSelection());
  expect(selected).toContain("sequence");
  await userEvent.keyboard(shortcut);
  expect(copied).toEqual([selected]);
  await act(async () => userEvent.click(preview));
  expect(first.querySelector("code")).toBeNull();
  expect(first.querySelector("img")).toBe(image);
  expect(image.clientWidth).toBeGreaterThan(0);
  expect([pane.scrollLeft, pane.scrollTop]).toEqual([180, 100]);
});

it("renders the Chinese sequence in earlier and current bot replies, including line breaks and numbering", async () => {
  vi.mocked(api.taskEvents).mockResolvedValue([
    message(fence(sample)), { task: 7, seq: 2, at: 0, type: "conversation_started" }, message(fence(sample), 3),
  ]);
  await render(true);
  await act(vi.dynamicImportSettled);
  await act(async () => document.querySelector<HTMLButtonElement>(".chat-earlier")!.click());
  await vi.waitFor(() => expect(document.images).toHaveLength(2), { timeout: 3000 });
  for (const image of document.images) {
    await image.decode();
    expect(image.naturalWidth).toBeGreaterThan(300);
    const doc = svg(image);
    for (const label of ["录音笔盒端", "角色纠正任务", "合并录音和转写", "定时扫描", "存在员工", "确认员工", "没有声纹", "等待建档"]) {
      expect(doc.documentElement.textContent).toContain(label);
    }
    expect([...doc.querySelectorAll(".noteText tspan")].map(el => el.textContent)).toEqual(["transStatus=2", "roleCorrStatus=0"]);
    expect(doc.querySelectorAll(".sequenceNumber")).toHaveLength(3);
  }
});

it("waits for the closing fence, keeps a completed diagram stable while streaming and follows the theme", async () => {
  const wide = fence("sequenceDiagram\nA->>B: Hello\nB->>C: Hello\nC->>D: Hello\nD->>E: Hello");
  vi.mocked(api.taskEvents).mockResolvedValue([message(wide)]);
  const draft = fence(sample);
  await render(false, draft.slice(0, -3));
  await vi.waitFor(() => expect(document.images).toHaveLength(1));
  expect(document.querySelector(".is-draft code")?.textContent?.trim()).toBe(sample);
  expect(document.querySelector(".is-draft .md button")).toBeNull();
  const scroller = document.images[0].parentElement!;
  await document.images[0].decode();
  expect(scroller.scrollWidth).toBeGreaterThan(scroller.clientWidth);
  await render(false, draft);
  await vi.waitFor(() => expect(document.images).toHaveLength(2));
  const image = document.images[1];
  const dark = image.src;
  await render(false, draft + "\n\nMore text");
  expect(document.images[1]).toBe(image);
  await act(async () => previewTheme({ id: "day", label: "Day", plugin: "test", base: "light", vars: {}, wallpaper: null }));
  await act(vi.dynamicImportSettled);
  await vi.waitFor(() => expect(image.src).not.toBe(dark));
  expect(svg(image).documentElement.textContent).toContain("等待建档");
});

it("falls back to code on invalid or configured diagrams and keeps untrusted content inert", async () => {
  const blocks = [
    "sequenceDiagram\nloop retry\nA->>B: missing end",
    "%%{init: { 'securityLevel': 'loose' }}%%\n" + sample,
    "---\nconfig:\n  theme: dark\n---\n" + sample,
  ];
  const untrusted = 'sequenceDiagram\nA->>B: <img src="https://example.invalid/pixel"><script>alert(1)</script>\nlink A: go @ https://example.invalid';
  vi.mocked(api.taskEvents).mockResolvedValue([message([...blocks.map(fence), fence(untrusted), fence(sample)].join("\n\n"))]);
  await render(false);
  await vi.waitFor(() => expect(document.querySelector(".md > :last-child img")).toBeTruthy());
  expect([...document.querySelectorAll("pre code.language-mermaid")].map(el => el.textContent?.trim())).toEqual(blocks);
  expect(document.querySelector(".md a, .md script, .md svg, .md img[src^='http']")).toBeNull();
  for (const image of document.images) expect(svg(image).querySelector("script, a, image, foreignObject, [onload]")).toBeNull();
});

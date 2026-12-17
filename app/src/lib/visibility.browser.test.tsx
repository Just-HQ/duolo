import { StrictMode, act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import "../styles.css";
import { PhoneApproval } from "../components/PhoneApproval";
import { RunningIcon } from "../components/StatusIcon";
import { WallpaperLayer } from "../components/WallpaperLayer";
import { api, type Diff } from "./api";
import { usePairing, usePhones } from "./phones";
import { useDiff } from "./useDiff";
import { onVisibility, pollVisible } from "./visibility";

vi.mock("./platform", () => ({ pluginFileUrl: () => "data:video/mp4,", localizeKeys: (text: string) => text }));
vi.mock("./theme", () => ({
  shownTheme: () => ({ wallpaper: { behind: ["terminal"], video: true, opacity: 1 } }),
  onAppearanceChange: () => () => {},
}));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let host: HTMLElement;
let hidden: boolean;
const original = Object.getOwnPropertyDescriptor(document, "hidden");

function hide(value: boolean) {
  hidden = value;
  document.dispatchEvent(new Event("visibilitychange"));
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  hidden = false;
  Object.defineProperty(document, "hidden", { configurable: true, get: () => hidden });
  host = document.body.appendChild(document.createElement("div"));
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  if (original) Object.defineProperty(document, "hidden", original);
  else Reflect.deleteProperty(document, "hidden");
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const count = { files: 1, insertions: 3, deletions: 2 };

function Counter({ task }: { task: number | null }) {
  const diff = useDiff(task);
  return <span>{diff?.insertions ?? "-"}</span>;
}

it("shares one Git count per visible task and stops after the last reader leaves", async () => {
  const read = vi.spyOn(api, "diffStat").mockImplementation(async () => ({ ...count }));
  const render = (tasks: (number | null)[]) => act(async () => {
    root.render(<StrictMode>{tasks.map((task, i) => <Counter key={i} task={task} />)}</StrictMode>);
  });
  await render([1, 1, 2, null]);
  expect(host.textContent).toBe("333-");
  expect(read.mock.calls).toEqual([[1], [2]]);
  await act(async () => vi.advanceTimersByTimeAsync(3000));
  expect(read).toHaveBeenCalledTimes(4);
  await render([1]);
  await act(async () => hide(true));
  await act(async () => vi.advanceTimersByTimeAsync(30_000));
  expect(read).toHaveBeenCalledTimes(4);
  read.mockResolvedValue({ ...count, insertions: 8 });
  await act(async () => hide(false));
  expect(host.textContent).toBe("8");
  expect(read).toHaveBeenCalledTimes(5);
  expect(read).toHaveBeenLastCalledWith(1);
  await render([]);
  await act(async () => vi.advanceTimersByTimeAsync(3000));
  expect(read).toHaveBeenCalledTimes(5);
});

it("ignores late counts and keeps the last good result on transient failures", async () => {
  let finish!: (diff: Diff) => void;
  const read = vi.spyOn(api, "diffStat").mockResolvedValue(count)
    .mockImplementationOnce(() => new Promise((resolve) => { finish = resolve; }));
  await act(async () => root.render(<Counter task={1} />));
  await act(async () => vi.advanceTimersByTimeAsync(3000));
  expect(read).toHaveBeenCalledTimes(1);
  await act(async () => root.render(<Counter task={2} />));
  await act(async () => finish({ ...count, insertions: 9 }));
  expect(host.textContent).toBe("3");
  read.mockRejectedValueOnce(new Error("offline"));
  await act(async () => vi.advanceTimersByTimeAsync(3000));
  expect(host.textContent).toBe("3");
  read.mockResolvedValue(null);
  await act(async () => vi.advanceTimersByTimeAsync(3000));
  expect(host.textContent).toBe("-");
});

it("starts in the background without polling or playing status animations", () => {
  hide(true);
  const tick = vi.fn();
  const stop = pollVisible(tick, 1000);
  const sync = onVisibility((visible) => document.documentElement.toggleAttribute("data-page-hidden", !visible));
  host.className = "status-running";
  try {
    vi.advanceTimersByTime(5000);
    expect(tick).not.toHaveBeenCalled();
    expect(getComputedStyle(host).animationPlayState).toBe("paused");
    hide(false);
    expect(getComputedStyle(host).animationPlayState).toBe("running");
    expect(tick).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(1000);
    expect(tick).toHaveBeenCalledTimes(2);
    hide(true);
    stop();
    hide(false);
    vi.advanceTimersByTime(3000);
    expect(tick).toHaveBeenCalledTimes(2);
  } finally {
    sync();
    stop();
    document.documentElement.removeAttribute("data-page-hidden");
  }
});

it("keeps video wallpaper paused on hidden startup and releases the listener on unmount", () => {
  hide(true);
  const play = vi.spyOn(HTMLMediaElement.prototype, "play").mockResolvedValue(undefined);
  const pause = vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(() => {});
  act(() => root.render(<WallpaperLayer region="terminal" />));
  expect(host.querySelector("video")?.autoplay).toBe(false);
  expect(play).not.toHaveBeenCalled();
  hide(false);
  expect(play).toHaveBeenCalledTimes(1);
  hide(true);
  expect(pause).toHaveBeenCalledTimes(2);
  act(() => root.render(null));
  hide(false);
  expect(play).toHaveBeenCalledTimes(1);
});

it("keeps a scanned phone out of the paired list until a decision, with rejection focused", async () => {
  vi.spyOn(api, "linkStatus").mockResolvedValue({ state: "online" });
  const list = vi.spyOn(api, "linkPhones").mockResolvedValue([]);
  vi.spyOn(api, "linkPair").mockResolvedValue({ link: "test", svg: "QR", expiresAt: Date.now() + 60000 });
  const decide = vi.spyOn(api, "linkDecidePairing").mockResolvedValue(undefined);
  function Paired() {
    const { phones, pending } = usePhones(2000);
    const { pairing, pair } = usePairing(phones, pending, vi.fn());
    return <><output>{phones?.length}</output><button onClick={pair}>{pairing?.svg}</button></>;
  }
  await act(async () => root.render(<><Paired /><PhoneApproval onError={vi.fn()} /></>));
  const code = host.querySelector("button")!;
  await act(async () => code.click());
  expect(code.textContent).toBe("QR");
  list.mockResolvedValue([{ id: "p", name: "Test phone", platform: "ios", pairedAt: 0, online: false, approval: "offer" }]);
  await act(async () => vi.advanceTimersByTimeAsync(2000));
  expect(host.querySelector("output")?.textContent).toBe("0");
  const dialog = host.querySelector('[role="alertdialog"]')!;
  expect(dialog).toBeTruthy();
  expect(document.activeElement).toBe(dialog.querySelector("button"));
  expect(decide).not.toHaveBeenCalled();
  list.mockResolvedValue([]);
  await act(async () => dialog.querySelector("button")!.click());
  expect(decide).toHaveBeenCalledWith("offer", false);
  expect(code.textContent).toBe("");
  expect(host.querySelector('[role="alertdialog"]')).toBeNull();
});

it("resumes a single shared phone poll at the fastest visible reader's interval", async () => {
  const status = vi.spyOn(api, "linkStatus").mockResolvedValue({ state: "online" });
  const phones = vi.spyOn(api, "linkPhones").mockResolvedValue([]);
  function Reader({ every }: { every: number }) {
    usePhones(every);
    return null;
  }
  hide(true);
  await act(async () => root.render(<><Reader every={15000} /><Reader every={2000} /></>));
  await act(async () => vi.advanceTimersByTimeAsync(30000));
  expect(status).not.toHaveBeenCalled();
  await act(async () => hide(false));
  expect(status).toHaveBeenCalledTimes(1);
  await act(async () => vi.advanceTimersByTimeAsync(2000));
  expect(phones).toHaveBeenCalledTimes(2);
  await act(async () => root.render(<Reader every={15000} />));
  await act(async () => vi.advanceTimersByTimeAsync(14000));
  expect(phones).toHaveBeenCalledTimes(2);
  await act(async () => vi.advanceTimersByTimeAsync(1000));
  expect(phones).toHaveBeenCalledTimes(3);
});

// The whole icon turns, not the arc inside it: browsers composite a box's transform but repaint a turning SVG part
// every frame.
it("turns the running icon as a whole and pauses it in the background", () => {
  act(() => root.render(<RunningIcon label="Working" />));
  const icon = host.querySelector("svg")!;
  const arc = host.querySelector(".state-arc")!;
  expect(getComputedStyle(icon).animationName).toBe("spin");
  expect(getComputedStyle(arc).animationName).toBe("none");
  document.documentElement.toggleAttribute("data-page-hidden", true);
  try {
    expect(getComputedStyle(icon).animationPlayState).toBe("paused");
  } finally {
    document.documentElement.toggleAttribute("data-page-hidden", false);
  }
});

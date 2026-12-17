import { expect, it } from "vitest";
import "../styles.css";

/**
 * A narrow pane's header as TaskView lays it out, before the toolbar decides whether it is crowded. The labels are
 * CJK: only such text wraps a character per line.
 */
function header(width: number) {
  const el = document.body.appendChild(document.createElement("header"));
  el.className = "topbar";
  el.style.width = `${width}px`;
  el.innerHTML = `
    <span class="topbar-title ellipsis">Duolo Bot</span>
    <span class="grow"></span>
    <div class="task-toolbar">
      <div class="toolbar-entry" data-entry="bot.new"><button class="btn small"><svg width="13" height="13"></svg>对话</button></div>
      <div class="toolbar-entry" data-entry="bot.archive"><button class="btn small"><svg width="13" height="13"></svg>归档</button></div>
      <button class="icon-btn more"><svg width="15" height="15"></svg></button>
    </div>`;
  return el;
}

it("keeps labelled buttons on one line, so a crowded toolbar overflows into More instead of squeezing them", () => {
  const el = header(160);
  try {
    for (const button of el.querySelectorAll<HTMLElement>(".btn")) {
      expect(button.scrollHeight).toBeLessThanOrEqual(button.clientHeight);
      expect(button.getBoundingClientRect().width).toBeGreaterThanOrEqual(button.scrollWidth);
    }
    // What TaskToolbar measures to tell it is crowded.
    const right = el.getBoundingClientRect().right - parseFloat(getComputedStyle(el).paddingRight);
    expect(el.querySelector(".more")!.getBoundingClientRect().right).toBeGreaterThan(right + 1);
  } finally {
    el.remove();
  }
});

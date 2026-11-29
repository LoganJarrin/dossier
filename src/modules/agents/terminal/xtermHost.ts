// The xterm.js instances, one per backend terminal, kept outside React so
// a tab's scrollback (5,000 lines, frontend only) survives the panel closing
// or the owner visiting another thread. Loaded only through TerminalArea's
// dynamic import: nothing else may import this file or xterm.
import { Terminal, type ITheme } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { events } from "@/lib/bindings";
import { errorMessage } from "@/lib/ipc";
import { exitNote, holdEarly, splitInput } from "./logic";
import { termApi, useTerminals } from "./store";

interface Grid {
  cols: number;
  rows: number;
}

interface Inst {
  term: Terminal;
  fit: FitAddon;
  el: HTMLDivElement;
  opened: boolean;
  /** Typed input not yet handed to the backend; sent in order, one call at a time. */
  queue: string;
  sending: boolean;
  sent: Grid;
  resizeTimer: ReturnType<typeof setTimeout> | null;
}

const insts = new Map<number, Inst>();
const early = new Map<number, string>();

void events.agentsTermOutput.listen((e) => {
  const { id, data } = e.payload;
  const inst = insts.get(id);
  if (inst) inst.term.write(data);
  else early.set(id, holdEarly(early.get(id) ?? "", data));
});

void events.agentsTermExit.listen((e) => {
  const { id, code, end } = e.payload;
  const note = exitNote(code, end);
  insts.get(id)?.term.write(`\r\n\x1b[2m[${note}]\x1b[0m\r\n`);
  markEnded(id);
  useTerminals.getState().end(id, note);
});

function theme(): ITheme {
  const s = getComputedStyle(document.documentElement);
  const dark = document.documentElement.classList.contains("dark");
  const v = (name: string, fallback: string) => s.getPropertyValue(name).trim() || fallback;
  const fg = v("--foreground", dark ? "#e7e7ea" : "#18181b");
  return {
    background: v("--background", dark ? "#161719" : "#fafafa"),
    foreground: fg,
    cursor: fg,
    cursorAccent: v("--background", dark ? "#161719" : "#fafafa"),
    selectionBackground: dark ? "#4b5a7a99" : "#a9bfff99",
  };
}

async function pump(id: number, inst: Inst) {
  inst.sending = true;
  try {
    while (inst.queue) {
      const chunk = inst.queue;
      inst.queue = "";
      for (const part of splitInput(chunk)) await termApi.write(id, part);
    }
  } catch (e) {
    inst.queue = "";
    inst.term.write(`\r\n\x1b[31m[${errorMessage(e)}]\x1b[0m\r\n`);
  } finally {
    inst.sending = false;
  }
}

/** Typing into a tab whose shell is gone does nothing. */
export function markEnded(id: number) {
  const inst = insts.get(id);
  if (inst) inst.term.options.disableStdin = true;
}

/**
 * The instance for a backend terminal, created on first use. Without
 * `grid` (a shell picked up after a reload) its size is unknown, so the
 * first fit always sends one.
 */
export function ensure(id: number, opened?: Grid): Inst {
  const have = insts.get(id);
  if (have) return have;
  const grid = opened ?? { cols: 80, rows: 24 };
  const term = new Terminal({
    scrollback: 5000,
    cols: grid.cols,
    rows: grid.rows,
    fontFamily: '"JetBrains Mono Variable", ui-monospace, Menlo, monospace',
    fontSize: 12,
    lineHeight: 1.15,
    cursorBlink: true,
    theme: theme(),
  });
  const fit = new FitAddon();
  term.loadAddon(fit);
  const el = document.createElement("div");
  el.style.width = "100%";
  el.style.height = "100%";
  const inst: Inst = { term, fit, el, opened: false, queue: "", sending: false, sent: opened ?? { cols: 0, rows: 0 }, resizeTimer: null };
  insts.set(id, inst);
  // ⌃` toggles the panel; the page's capture listener handles it.
  term.attachCustomKeyEventHandler((ev) => !(ev.ctrlKey && ev.code === "Backquote"));
  term.onData((d) => {
    inst.queue += d;
    if (!inst.sending) void pump(id, inst);
  });
  const held = early.get(id);
  if (held) {
    term.write(held);
    early.delete(id);
  }
  return inst;
}

/** Fit the visible terminal to its box and tell the backend the new grid. */
export function refit(id: number) {
  const inst = insts.get(id);
  if (!inst || !inst.opened || inst.el.offsetWidth === 0 || inst.el.offsetHeight === 0) return;
  inst.fit.fit();
  const { cols, rows } = inst.term;
  if (cols === inst.sent.cols && rows === inst.sent.rows) return;
  inst.sent = { cols, rows };
  if (inst.resizeTimer) clearTimeout(inst.resizeTimer);
  inst.resizeTimer = setTimeout(() => {
    inst.resizeTimer = null;
    termApi.resize(id, cols, rows).catch(() => {});
  }, 60);
}

/** Show terminal `id` in `host`, replacing whichever was shown there. */
export function attach(id: number, host: HTMLElement) {
  const inst = ensure(id);
  if (inst.el.parentElement !== host) host.replaceChildren(inst.el);
  inst.term.options.theme = theme();
  if (!inst.opened) {
    inst.term.open(inst.el);
    inst.opened = true;
  }
  refit(id);
  inst.term.refresh(0, inst.term.rows - 1);
  inst.term.focus();
}

export function dispose(id: number) {
  const inst = insts.get(id);
  early.delete(id);
  if (!inst) return;
  if (inst.resizeTimer) clearTimeout(inst.resizeTimer);
  inst.term.dispose();
  inst.el.remove();
  insts.delete(id);
}

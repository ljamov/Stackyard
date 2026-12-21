// The terminal: as many shells as wanted, each with its own tab in the
// terminal's strip, kept running while the panel is closed or shows another
// tab. The terminal sits in the panel, or in a tab of the main area, and
// shells can be popped out into windows of their own, several to a window
// as tabs, the way a browser holds pages. xterm.js is loaded the
// first time the terminal shows, so the window starts no slower for it.
//
// The shells live in the app, not the window: a window opened again picks
// up the ones still running, with what they printed.

import { useEffect, useState } from "react";
import type { Terminal } from "@xterm/xterm";
import type { FitAddon } from "@xterm/addon-fit";
import type { SearchAddon } from "@xterm/addon-search";
import { api, errorText, type BrokenTool, type ConsoleInfo, type ShellChoice } from "./api";
import { setLayout } from "./layout";
import { reorder } from "./tabDrag";
import { keyOf, keysFor } from "./keybindings";
import { onPaint, paintedColors, terminalTheme } from "./theme";
import { agentForCommand, agentForOutput, QUIET_MS, TypedLine, type AgentRun } from "./agentRuns";

export type { AgentRun };

/** Commands that still work while typing in the terminal; every other key goes to the shell. */
export const TERMINAL_COMMANDS = [
  "workbench.commands",
  "view.terminal",
  "view.panel",
  "workbench.focusNextPart",
  "workbench.focusPreviousPart",
  "view.zoomIn",
  "view.zoomOut",
  "view.zoomReset",
];

/** Lines kept above the screen, to scroll back to. */
export const SCROLLBACK = 10_000;
const FONT_KEY = "stackyard.terminal.fontSize";
export const FONT_SIZE = { min: 9, max: 28, default: 13 };

/** One shell, as the window shows it. */
export type TerminalSession = {
  /** Stays the same when the shell restarts. */
  key: number;
  /** The app's number for the running shell; null once it ended. */
  id: number | null;
  /** The folder the shell started in; null for the home folder. */
  folder: string | null;
  /** What the folder is called: a site's address, or null for the home folder. */
  label: string | null;
  /** Which shell, from api.consoleShells(); null for the default. */
  shell: string | null;
  running: boolean;
  error: string | null;
  /** AI tools installed with npm that no longer start; installing them again fixes them. */
  broken: BrokenTool[];
  /** Shown in a terminal window of its own. */
  poppedOut: boolean;
  /** That window's label (`terminal-…`); null in the main window. */
  window: string | null;
  /** Scrolled up from the newest line. */
  scrolledUp: boolean;
  /** The AI coding agent running in it, if any. */
  agent: AgentRun | null;
};

export type TerminalState = {
  sessions: TerminalSession[];
  active: number | null;
  shells: ShellChoice[];
  fontSize: number;
};

/** A shell's terminal on screen, with the add-ons it needs. */
export type Screen = {
  term: Terminal;
  fit: FitAddon;
  search: SearchAddon;
  host: HTMLDivElement;
};

type Live = TerminalSession & { screen: Screen };

let sessions: Live[] = [];
let active: number | null = null;
let shells: ShellChoice[] = [];
let fontSize = loadFontSize();
let nextKey = 1;
let state: TerminalState = { sessions: [], active: null, shells: [], fontSize };
const listeners = new Set<(s: TerminalState) => void>();

function loadFontSize(): number {
  try {
    const n = Number(localStorage.getItem(FONT_KEY));
    return n >= FONT_SIZE.min && n <= FONT_SIZE.max ? n : FONT_SIZE.default;
  } catch {
    return FONT_SIZE.default;
  }
}

function publish() {
  state = {
    sessions: sessions.map(({ screen: _, ...s }) => s),
    active,
    shells,
    fontSize,
  };
  listeners.forEach((l) => l(state));
}

function update(key: number, change: Partial<TerminalSession>) {
  sessions = sessions.map((s) => (s.key === key ? { ...s, ...change } : s));
  publish();
}

const byKey = (key: number | null) => sessions.find((s) => s.key === key);
const byId = (id: number) => sessions.find((s) => s.id === id);

type Modules = {
  Terminal: typeof import("@xterm/xterm").Terminal;
  FitAddon: typeof import("@xterm/addon-fit").FitAddon;
  SearchAddon: typeof import("@xterm/addon-search").SearchAddon;
  WebLinksAddon: typeof import("@xterm/addon-web-links").WebLinksAddon;
  Unicode11Addon: typeof import("@xterm/addon-unicode11").Unicode11Addon;
};

let modules: Promise<Modules> | null = null;

/** xterm.js and its add-ons, loaded once. */
export function loadXterm(): Promise<Modules> {
  modules ??= Promise.all([
    import("@xterm/xterm"),
    import("@xterm/addon-fit"),
    import("@xterm/addon-search"),
    import("@xterm/addon-web-links"),
    import("@xterm/addon-unicode11"),
    import("@xterm/xterm/css/xterm.css"),
    // The terminal measures its letters once; the font must be there by then.
    document.fonts?.load(`${FONT_SIZE.default}px "Geist Mono"`).catch(() => []),
  ]).then(([xterm, fit, search, links, unicode]) => ({
    Terminal: xterm.Terminal,
    FitAddon: fit.FitAddon,
    SearchAddon: search.SearchAddon,
    WebLinksAddon: links.WebLinksAddon,
    Unicode11Addon: unicode.Unicode11Addon,
  }));
  return modules;
}

const isWindows = typeof navigator !== "undefined" && /Windows/i.test(navigator.userAgent);

/** Opens a web address a program printed; anything else is left alone. */
function openLink(uri: string) {
  if (/^https?:\/\//i.test(uri)) void api.openLink(uri).catch(() => {});
}

/** Copies the selection, if any; true when something was copied. */
export function copySelection(term: Terminal): boolean {
  const text = term.getSelection();
  if (!text) return false;
  void navigator.clipboard?.writeText(text).catch(() => {});
  term.clearSelection();
  return true;
}

/** Types the clipboard's text into the shell. */
export async function pasteClipboard(term: Terminal) {
  try {
    const text = await navigator.clipboard.readText();
    if (text) term.paste(text);
  } catch {
    // No clipboard access here; Ctrl+V still pastes.
  }
  term.focus();
}

export type ScreenEvents = {
  onData: (data: string) => void;
  onResize: (cols: number, rows: number) => void;
  /** Ctrl+F, or the search button. */
  onFind?: () => void;
  onScrolledUp?: (up: boolean) => void;
  /** A key pressed in the terminal; true when the window used it, so the shell doesn't get it. */
  onKey?: (e: KeyboardEvent) => boolean;
};

/**
 * A terminal on screen, with web addresses clickable, Ctrl+C copying a
 * selection (and stopping the program otherwise), Ctrl+V pasting, Ctrl+F
 * searching and Ctrl+wheel changing the letter size. Not yet in the page:
 * put `host` where it should show.
 */
export async function makeScreen(events: ScreenEvents): Promise<Screen> {
  const m = await loadXterm();
  const body = getComputedStyle(document.documentElement);
  const term = new m.Terminal({
    fontFamily: `${body.getPropertyValue("--mono").trim() || '"Geist Mono"'}, Consolas, monospace`,
    fontSize,
    lineHeight: 1.15,
    cursorBlink: true,
    cursorStyle: "bar",
    cursorInactiveStyle: "outline",
    scrollback: SCROLLBACK,
    // A screen a program clears goes up into the lines above, not away.
    scrollOnEraseInDisplay: true,
    fastScrollSensitivity: 5,
    drawBoldTextInBrightColors: true,
    minimumContrastRatio: 4.5,
    rightClickSelectsWord: false,
    allowProposedApi: true,
    // ConPTY repaints the screen itself; tell xterm.js so lines aren't lost
    // when the terminal grows or wraps.
    windowsPty: isWindows ? { backend: "conpty" } : undefined,
    theme: terminalTheme(paintedColors()),
    // Links programs mark as such (Claude Code's, for one) open in the browser.
    linkHandler: { activate: (_e, uri) => openLink(uri), allowNonHttpProtocols: false },
  });
  const fit = new m.FitAddon();
  const search = new m.SearchAddon();
  term.loadAddon(fit);
  term.loadAddon(search);
  term.loadAddon(new m.WebLinksAddon((_e, uri) => openLink(uri)));
  const unicode = new m.Unicode11Addon();
  term.loadAddon(unicode);
  term.unicode.activeVersion = "11";

  const host = document.createElement("div");
  host.className = "terminal-host";
  term.open(host);
  term.attachCustomKeyEventHandler((e) => {
    if (e.type !== "keydown") return true;
    if (events.onKey?.(e)) {
      e.preventDefault();
      return false;
    }
    const key = keyOf(e);
    // The few window shortcuts that work in the terminal are not sent to the shell.
    if (key && TERMINAL_COMMANDS.some((c) => keysFor(c).includes(key))) return false;
    const ctrl = e.ctrlKey || e.metaKey;
    const k = e.key.toLowerCase();
    if (ctrl && k === "c" && (e.shiftKey || term.hasSelection())) {
      copySelection(term);
      e.preventDefault();
      return false;
    }
    // Left to the browser, which pastes into the terminal.
    if (ctrl && k === "v") return false;
    if (ctrl && !e.shiftKey && k === "f" && events.onFind) {
      e.preventDefault();
      events.onFind();
      return false;
    }
    if (e.shiftKey && (e.key === "PageUp" || e.key === "PageDown")) {
      term.scrollPages(e.key === "PageUp" ? -1 : 1);
      return false;
    }
    if (ctrl && e.shiftKey && (e.key === "Home" || e.key === "End")) {
      if (e.key === "Home") term.scrollToTop();
      else term.scrollToBottom();
      return false;
    }
    return true;
  });
  // Ctrl+wheel: letter size, for every terminal.
  host.addEventListener(
    "wheel",
    (e) => {
      if (!e.ctrlKey) return;
      e.preventDefault();
      e.stopPropagation();
      setFontSize(fontSize + (e.deltaY < 0 ? 1 : -1));
    },
    { capture: true, passive: false },
  );
  // Right-click copies the selection, or pastes when nothing is selected.
  host.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    if (!copySelection(term)) void pasteClipboard(term);
  });
  term.onData(events.onData);
  term.onResize(({ cols, rows }) => events.onResize(cols, rows));
  term.onScroll(() => {
    const b = term.buffer.active;
    events.onScrolledUp?.(b.viewportY < b.baseY);
  });
  term.onWriteParsed(() => {
    const b = term.buffer.active;
    events.onScrolledUp?.(b.viewportY < b.baseY);
  });
  onPaint((c) => (term.options.theme = terminalTheme(c)));
  fontListeners.add((size) => {
    term.options.fontSize = size;
    try {
      fit.fit();
    } catch {
      // Not on screen; fits when it is.
    }
  });
  return { term, fit, search, host };
}

const fontListeners = new Set<(size: number) => void>();

/** Sets the letter size of every terminal. */
export function setFontSize(size: number) {
  const next = Math.min(FONT_SIZE.max, Math.max(FONT_SIZE.min, Math.round(size)));
  if (next === fontSize) return;
  fontSize = next;
  try {
    localStorage.setItem(FONT_KEY, String(next));
  } catch {
    // Kept until the app closes.
  }
  fontListeners.forEach((l) => l(next));
  publish();
}

const GPU_KEY = "stackyard.terminal.gpu";
const onGpu = new WeakSet<Screen>();

/**
 * Draws `screen` with the graphics card (xterm.js's WebGL renderer), which
 * keeps scrolling and fast output smooth. Only once the terminal is on the
 * page and has a size: started in a hidden or detached host, the renderer
 * measures the wrong pixel ratio. If the graphics card is missing or its
 * context is lost, the terminal goes back to drawing with HTML, as before.
 */
async function drawWithGpu(screen: Screen) {
  if (onGpu.has(screen) || !screen.host.isConnected || screen.host.clientWidth === 0) return;
  try {
    if (localStorage.getItem(GPU_KEY) === "off") return;
  } catch {
    // No storage: the default, on.
  }
  onGpu.add(screen);
  try {
    const { WebglAddon } = await import("@xterm/addon-webgl");
    const gpu = new WebglAddon();
    gpu.onContextLoss(() => gpu.dispose());
    screen.term.loadAddon(gpu);
  } catch {
    // No WebGL2 here: HTML drawing stays.
  }
}

/** Keeps `screen` sized to `container` while it is in it; returns the undo. */
export function fitInto(screen: Screen, container: HTMLElement, focus = true): () => void {
  container.appendChild(screen.host);
  const fitNow = () => {
    if (!container.isConnected || container.clientWidth === 0) return;
    try {
      screen.fit.fit();
    } catch {
      // Hidden for a moment; fits on the next change.
    }
    void drawWithGpu(screen);
  };
  fitNow();
  const observer = new ResizeObserver(fitNow);
  observer.observe(container);
  if (focus) screen.term.focus();
  return () => {
    observer.disconnect();
    if (screen.host.parentElement === container) screen.host.remove();
  };
}

// --- The main window's shells ---

let started: Promise<void> | null = null;

/** Listens to the shells and picks up the ones still running from before. */
function start(): Promise<void> {
  started ??= (async () => {
    void api.onConsoleOutput((id, data, seq) => {
      const s = byId(id);
      if (s && seq > (skipUpTo.get(id) ?? 0)) {
        // A shell in a window of its own is drawn there only; this screen
        // is filled from its history when it comes back.
        const held = redrawing.get(id);
        if (held) held.push({ seq, data });
        else if (!s.poppedOut) s.screen.term.write(data);
        noteOutput(s.key, data);
      }
    });
    void api.onConsoleExit((id) => {
      const s = byId(id);
      if (!s) return;
      update(s.key, { id: null, running: false, poppedOut: false, window: null, agent: null });
      s.screen.term.write("\r\n\x1b[2m[The shell ended. Press Enter to start a new one.]\x1b[0m\r\n");
    });
    void api.onConsolePlaced((info) => {
      const s = byId(info.id);
      if (s) {
        const wasAway = s.poppedOut;
        update(s.key, { poppedOut: info.window !== null, window: info.window });
        // Back here: the window it was in had its own size, and what it
        // printed meanwhile was drawn only there.
        if (info.window === null) {
          const { term } = s.screen;
          void api.consoleResize(info.id, term.cols, term.rows).catch(() => {});
          if (wasAway) void redraw(s.key, info.id);
        }
      } else if (info.window !== null) {
        // Started in a terminal window: listed here too.
        void adopt(info);
      }
    });
    void api.onConsoleClosed((id) => {
      const s = byId(id);
      if (s) drop(s);
    });
    setInterval(watchAgents, 1000);
    shells = await api.consoleShells().catch(() => []);
    const open = await api.consoleList().catch(() => []);
    for (const info of open) await adopt(info);
    publish();
  })();
  return started;
}

/** Draws a shell's screen again from the history the backend keeps. */
async function redraw(key: number, id: number) {
  const held: { seq: number; data: string }[] = [];
  redrawing.set(id, held);
  const history = await api.consoleHistory(id).catch(() => null);
  redrawing.delete(id);
  const s = byKey(key);
  if (!s || s.id !== id) return;
  if (history) {
    skipUpTo.set(id, history.seq);
    s.screen.term.reset();
    s.screen.term.write(history.text);
  }
  const after = history?.seq ?? 0;
  for (const h of held) if (h.seq > after && !s.poppedOut) s.screen.term.write(h.data);
}

/** Output that came while a screen is being drawn again, by shell. */
const redrawing = new Map<number, { seq: number; data: string }[]>();

const adopting = new Set<number>();

/** Lists a shell this window didn't start: one from before, or one started in a terminal window. */
async function adopt(info: ConsoleInfo) {
  if (byId(info.id) || adopting.has(info.id)) return;
  adopting.add(info.id);
  try {
    const before = active;
    const live = await addSession(info.folder, info.label, info.shell);
    live.id = info.id;
    live.running = true;
    live.window = info.window;
    live.poppedOut = info.window !== null;
    // One started elsewhere doesn't take this window's place.
    if (info.window !== null && before !== null) active = before;
    const history = await api.consoleHistory(info.id).catch(() => ({ text: "", seq: 0 }));
    skipUpTo.set(info.id, history.seq);
    live.screen.term.write(history.text);
    publish();
  } finally {
    adopting.delete(info.id);
  }
}

/** Output a shell printed before its history was read, which the history holds already. */
const skipUpTo = new Map<number, number>();

async function addSession(folder: string | null, label: string | null, shell: string | null): Promise<Live> {
  const key = nextKey++;
  const screen = await makeScreen({
    onData: (data) => {
      const s = byKey(key);
      if (!s) return;
      noteTyped(key, data);
      if (s.id !== null) void api.consoleWrite(s.id, data).catch(() => {});
      // After the shell ended, Enter starts a new one in the same folder.
      else if (data === "\r") void run(key);
    },
    onResize: (cols, rows) => {
      const s = byKey(key);
      if (s?.id != null && !s.poppedOut) void api.consoleResize(s.id, cols, rows).catch(() => {});
    },
    onFind: () => findListeners.forEach((l) => l(key)),
    onScrolledUp: (up) => {
      const s = byKey(key);
      if (s && s.scrolledUp !== up) update(key, { scrolledUp: up });
    },
  });
  const live: Live = {
    key,
    id: null,
    folder,
    label,
    shell,
    running: false,
    error: null,
    broken: [],
    poppedOut: false,
    window: null,
    scrolledUp: false,
    agent: null,
    screen,
  };
  sessions = [...sessions, live];
  active = key;
  publish();
  return live;
}

const findListeners = new Set<(key: number) => void>();

/** Calls `listener` with the shell whose search Ctrl+F opened. */
export function onFind(listener: (key: number) => void): () => void {
  findListeners.add(listener);
  return () => void findListeners.delete(listener);
}

/** Starts (or starts again) the shell of session `key`. */
async function run(key: number) {
  const s = byKey(key);
  if (!s) return;
  const { term, fit } = s.screen;
  if (s.id !== null) {
    void api.consoleClose(s.id);
    term.reset();
  }
  update(key, { id: null, running: false, error: null, poppedOut: false, window: null });
  try {
    fit.fit();
  } catch {
    // Not on screen yet; the size is sent once it is.
  }
  try {
    const opened = await api.consoleOpen(s.folder, s.label, s.shell, term.cols, term.rows);
    const now = byKey(key);
    if (!now) {
      void api.consoleClose(opened.id);
      return;
    }
    now.id = opened.id;
    update(key, { id: opened.id, running: true, broken: opened.broken });
  } catch (e) {
    update(key, { error: errorText(e) });
  }
}

/** Shows the terminal where it lives: its tab in the main area, else the panel. */
export function showTerminal() {
  setLayout((l) => (l.tabs.includes("terminal") ? { active: "terminal" } : { panel: true, panelTab: "terminal" }));
}

/**
 * Shows the terminal, with a shell in `folder` (a site's): the one already
 * running there, or a new one.
 */
export function openTerminal(folder: string | null = null, label: string | null = null) {
  showTerminal();
  void (async () => {
    await start();
    const there = sessions.find((s) => s.folder === folder && s.running);
    if (there) {
      active = there.key;
      publish();
      return;
    }
    await newTerminal(folder, label);
  })();
}

/** A new shell, in `folder` (the active one's when left out) and `shell` (the default when null). */
export async function newTerminal(folder?: string | null, label?: string | null, shell: string | null = null): Promise<number> {
  await start();
  const from = byKey(active);
  const live = await addSession(
    folder === undefined ? (from?.folder ?? null) : folder,
    label === undefined ? (from?.label ?? null) : (label ?? null),
    shell,
  );
  await run(live.key);
  return live.key;
}

let ensuring: Promise<void> | null = null;

/** Makes sure there is a shell to show once the terminal is on screen. */
export function ensureTerminal(): Promise<void> {
  ensuring ??= (async () => {
    await start();
    if (sessions.length === 0) await newTerminal(null, null);
  })().finally(() => (ensuring = null));
  return ensuring;
}

export function selectTerminal(key: number) {
  const s = byKey(key);
  if (!s) return;
  active = key;
  if (s.agent?.attention) update(key, { agent: { ...s.agent, attention: false } });
  else publish();
}

// --- AI agents in the shells ---

const NOTICE_KEY = "stackyard.agent.notices";
/** A run shorter than this (a quick answer) brings no notice. */
const NOTICE_AFTER_MS = 20_000;

/** Whether a system notice comes when an agent stops and waits (on unless switched off). */
export function agentNotices(): boolean {
  return localStorage.getItem(NOTICE_KEY) !== "off";
}

export function setAgentNotices(on: boolean) {
  localStorage.setItem(NOTICE_KEY, on ? "on" : "off");
}

const typedLines = new Map<number, TypedLine>();
const lastOutput = new Map<number, number>();
let agentTicks = 0;

function noteTyped(key: number, data: string) {
  let typed = typedLines.get(key);
  if (!typed) typedLines.set(key, (typed = new TypedLine()));
  const line = typed.feed(data);
  const s = byKey(key);
  if (!s) return;
  if (line !== null && !s.agent) {
    const tool = agentForCommand(line);
    if (tool) startRun(key, tool.tool, tool.name);
  } else if (s.agent?.attention) {
    update(key, { agent: { ...s.agent, attention: false } });
  }
}

function noteOutput(key: number, data: string) {
  lastOutput.set(key, Date.now());
  const s = byKey(key);
  if (!s) return;
  if (!s.agent) {
    const tool = agentForOutput(data);
    if (tool) startRun(key, tool.tool, tool.name);
  } else if (s.agent.state !== "working") {
    update(key, { agent: { ...s.agent, state: "working" } });
  }
}

function startRun(key: number, tool: string, name: string) {
  lastOutput.set(key, Date.now());
  update(key, { agent: { tool, name, state: "working", since: Date.now(), attention: false } });
}

let reported = "";

/** Tells the app which agents run and which wait, for the phone page (Pro remote access). */
function reportAgents() {
  const list = sessions
    .filter((s) => s.agent)
    .map((s) => ({ title: s.agent!.name, site: s.label, state: s.agent!.state === "waiting" ? ("waiting" as const) : ("working" as const) }));
  const text = JSON.stringify(list);
  if (text === reported) return;
  reported = text;
  void api.agentStates(list).catch(() => {});
}

/** Once a second: agents gone quiet are waiting; every few seconds, agents that ended are dropped. */
function watchAgents() {
  agentTicks += 1;
  reportAgents();
  const now = Date.now();
  for (const s of sessions) {
    if (!s.agent) continue;
    if (s.agent.state === "working" && now - (lastOutput.get(s.key) ?? 0) > QUIET_MS) {
      const unseen = s.key !== active || document.hidden;
      update(s.key, { agent: { ...s.agent, state: "waiting", attention: unseen } });
      // Someone looking elsewhere hears that it is their turn.
      if ((document.hidden || !document.hasFocus()) && agentNotices() && now - s.agent.since > NOTICE_AFTER_MS) {
        void api.notify(`${s.agent.name} is waiting`, `${s.label ?? "A terminal"}: it stopped and may need your answer.`).catch(() => {});
      }
    }
    // A program takes a moment to start after its command is typed.
    if (agentTicks % 3 === 0 && s.id !== null && now - s.agent.since > 6000) {
      const key = s.key;
      void api
        .consoleBusy(s.id)
        .then((program) => {
          const now = byKey(key);
          if (!program && now?.agent) update(key, { agent: null });
        })
        .catch(() => {});
    }
  }
}

/**
 * Starts an AI agent in a new terminal in `folder`, with `prompt` as its
 * first request when given. `command` is the agent's command, e.g. `claude`.
 */
export async function startAgent(folder: string, label: string, command: string, prompt: string) {
  showTerminal();
  const key = await newTerminal(folder, label);
  // Double quotes would end the argument in every Windows shell.
  const request = prompt.trim().replace(/"/g, "'").replace(/\r?\n/g, " ");
  typeInto(key, request ? `${command} "${request}"\r` : `${command}\r`);
  const tool = agentForCommand(command);
  if (tool) startRun(key, tool.tool, tool.name);
}

/** Shows the terminal with the shell `key`. */
export function showSession(key: number) {
  showTerminal();
  selectTerminal(key);
}

/** Starts the shell again in its folder. */
export function restartTerminal(key = active) {
  if (key !== null) void run(key);
}

/** Ends a shell and removes its tab. */
export function closeTerminal(key: number) {
  const s = byKey(key);
  if (!s) return;
  if (s.id !== null) void api.consoleClose(s.id);
  drop(s);
}

/** Removes a shell's tab; the shell has ended or is being ended. */
function drop(s: Live) {
  const key = s.key;
  s.screen.term.dispose();
  s.screen.host.remove();
  const at = sessions.indexOf(s);
  sessions = sessions.filter((x) => x !== s);
  if (active === key) active = (sessions[Math.min(at, sessions.length - 1)] ?? sessions[0])?.key ?? null;
  publish();
}

/** The program a shell is running, if any, to ask before ending it. */
export async function busyWith(key: number): Promise<string | null> {
  const s = byKey(key);
  if (s?.id == null) return null;
  return api.consoleBusy(s.id).catch(() => null);
}

/** Types `text` into a shell, as if typed, and shows it. */
export function typeInto(key: number, text: string) {
  const s = byKey(key);
  if (s?.id == null) return;
  void api.consoleWrite(s.id, text).catch(() => {});
  s.screen.term.focus();
}

/** Shows the terminal with a new shell in `folder` running `command`. */
export function runInTerminal(folder: string, label: string, command: string) {
  showTerminal();
  void newTerminal(folder, label).then((key) => typeInto(key, `${command}\r`));
}

export function dismissBroken(key: number) {
  update(key, { broken: [] });
}

/** A label for a new terminal window. */
export function newWindowLabel(): string {
  return `terminal-w${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
}

/** The title of a terminal window showing a shell in the folder called `label`. */
export function windowTitle(label: string | null): string {
  return `${label ?? "Terminal"} · Stackyard`;
}

/**
 * Shows a shell in a terminal window: `into`, one already open, or a new
 * window when left out.
 */
export async function popOut(key: number, into?: string) {
  const s = byKey(key);
  if (s?.id == null) return;
  const window = into ?? newWindowLabel();
  update(key, { poppedOut: true, window });
  try {
    await api.consolePlace(s.id, window);
    await api.consoleWindow(window, windowTitle(s.label));
  } catch (e) {
    update(key, { poppedOut: false, window: null, error: errorText(e) });
  }
}

/** A new shell, like the shown one, in a terminal window of its own. */
export async function newTerminalWindow(folder?: string | null, label?: string | null, shell: string | null = null) {
  const key = await newTerminal(folder, label, shell);
  await popOut(key);
}

/** A terminal window, with the folder names of the shells in it (null: the home folder). */
export type TerminalWindowInfo = { window: string; names: (string | null)[] };

/** The terminal windows open now, each with the names of the shells in it. */
export function terminalWindows(list: { window: string | null; label: string | null }[]): TerminalWindowInfo[] {
  const found = new Map<string, (string | null)[]>();
  for (const s of list) {
    if (!s.window) continue;
    found.set(s.window, [...(found.get(s.window) ?? []), s.label]);
  }
  return [...found].map(([window, names]) => ({ window, names }));
}

/** Brings a shell back from its terminal window. */
export function dock(key: number) {
  const s = byKey(key);
  if (s?.id != null) void api.consolePlace(s.id, null).catch(() => {});
}

/** Puts tab `key` in the place of tab `over`. */
export function moveSession(key: number, over: number) {
  sessions = reorder(sessions, (s) => s.key, key, over);
  publish();
}

/** A tab let go of outside the main window: it goes to the window there, or a new one. */
export async function dropOutside(key: number) {
  const s = byKey(key);
  if (s?.id == null) return;
  try {
    await api.consoleDrop(s.id, windowTitle(s.label));
  } catch (e) {
    update(key, { error: errorText(e) });
  }
}

/** The shell `key`'s terminal, for the component that shows it. */
export function screenOf(key: number): Screen | null {
  return byKey(key)?.screen ?? null;
}

/** Moves the terminal from the panel into a tab of the main area, or back. */
export function moveTerminal(toTab: boolean) {
  setLayout((l) => {
    if (toTab) {
      const tabs = l.tabs.includes("terminal") ? l.tabs : [...l.tabs, "terminal" as const];
      return { tabs, active: "terminal", panel: l.panelTab === "terminal" ? false : l.panel };
    }
    const tabs = l.tabs.filter((t) => t !== "terminal");
    const active = l.active === "terminal" ? (tabs[tabs.length - 1] ?? null) : l.active;
    return { tabs, active, panel: true, panelTab: "terminal" };
  });
}

export function useTerminal(): TerminalState {
  const [value, setValue] = useState(state);
  useEffect(() => {
    listeners.add(setValue);
    setValue(state);
    return () => void listeners.delete(setValue);
  }, []);
  return value;
}

import { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, type ConsoleInfo, type ShellChoice } from "../lib/api";
import {
  copySelection,
  FONT_SIZE,
  fitInto,
  makeScreen,
  newWindowLabel,
  setFontSize,
  terminalWindows,
  windowTitle,
  type Screen,
  type TerminalWindowInfo,
} from "../lib/terminal";
import { reorder, useTabDrag } from "../lib/tabDrag";
import { useT } from "../lib/i18n";
import { Icon } from "./Icon";
import { FindBar, useMenuClose, WindowMenu } from "./TerminalPane";

/** One shell, as a tab of this window. */
type Tab = {
  id: number;
  folder: string | null;
  label: string | null;
  shell: string;
  ended: boolean;
  scrolledUp: boolean;
  screen: Screen;
};

/** Output for a tab whose history is still being read is held until it is. */
type Feed = { upTo: number; held: { data: string; seq: number }[]; screen: Screen };

type Confirm = { id: number; program: string };

/** This window, when in the app; null in the browser preview. */
function thisWindow() {
  try {
    return getCurrentWindow();
  } catch {
    return null;
  }
}

/**
 * A window of terminals popped out of the main window, as tabs, the way a
 * browser holds pages: a new terminal opens as a tab here or in a window of
 * its own, and tabs move to other windows by menu or by dragging them out.
 * Closing the window puts its terminals back in the main window, still
 * running; the window closes by itself once its last tab has gone.
 */
export function TerminalWindow({ label: me }: { label: string }) {
  const t = useT();
  const box = useRef<HTMLDivElement>(null);
  const tabsRef = useRef<Tab[]>([]);
  const feeds = useRef(new Map<number, Feed>());
  const adding = useRef(new Set<number>());
  const loaded = useRef(false);
  const [tabs, setTabs] = useState<Tab[]>([]);
  const [active, setActive] = useState<number | null>(null);
  const activeRef = useRef<number | null>(null);
  const [shells, setShells] = useState<ShellChoice[]>([]);
  const [finding, setFinding] = useState(false);
  const [size, setSize] = useState<number>(FONT_SIZE.default);
  const [newMenu, setNewMenu] = useState(false);
  const [moveMenu, setMoveMenu] = useState<TerminalWindowInfo[] | null>(null);
  const [confirm, setConfirm] = useState<Confirm | null>(null);
  const [error, setError] = useState<string | null>(null);

  const shown = tabs.find((x) => x.id === active) ?? null;
  const name = (tab: Tab) => tab.label ?? t("Home folder");

  const commit = (next: Tab[]) => {
    tabsRef.current = next;
    setTabs(next);
  };
  const show = (id: number | null) => {
    activeRef.current = id;
    setActive(id);
  };
  const patch = (id: number, change: Partial<Tab>) =>
    commit(tabsRef.current.map((x) => (x.id === id ? { ...x, ...change } : x)));

  /** Drops a tab (its shell ended, closed or moved to another window). */
  const removeTab = useCallback((id: number) => {
    adding.current.delete(id);
    feeds.current.delete(id);
    const tab = tabsRef.current.find((x) => x.id === id);
    if (!tab) return;
    const at = tabsRef.current.indexOf(tab);
    tab.screen.term.dispose();
    tab.screen.host.remove();
    const next = tabsRef.current.filter((x) => x !== tab);
    commit(next);
    if (activeRef.current === id) show((next[Math.min(at, next.length - 1)] ?? null)?.id ?? null);
    if (next.length === 0 && loaded.current) void thisWindow()?.close();
  }, []);

  // Keys this window uses before the shell sees them, browser-like.
  const keyRef = useRef<(e: KeyboardEvent) => boolean>(() => false);

  /** Shows a shell that is placed in this window as a tab. */
  const addTab = useCallback(async (info: ConsoleInfo, focus: boolean) => {
    if (tabsRef.current.some((x) => x.id === info.id) || adding.current.has(info.id)) return;
    adding.current.add(info.id);
    const id = info.id;
    const screen = await makeScreen({
      onData: (data) => void api.consoleWrite(id, data).catch(() => {}),
      onResize: (cols, rows) => void api.consoleResize(id, cols, rows).catch(() => {}),
      onFind: () => setFinding(true),
      onScrolledUp: (up) => {
        const tab = tabsRef.current.find((x) => x.id === id);
        if (tab && tab.scrolledUp !== up) patch(id, { scrolledUp: up });
      },
      onKey: (e) => keyRef.current(e),
    });
    const feed: Feed = { upTo: Number.POSITIVE_INFINITY, held: [], screen };
    feeds.current.set(id, feed);
    const history = await api.consoleHistory(id).catch(() => ({ text: "", seq: 0 }));
    // Moved on, or closed, while its history was read.
    if (!adding.current.has(id)) {
      screen.term.dispose();
      return;
    }
    adding.current.delete(id);
    screen.term.write(history.text);
    feed.upTo = history.seq;
    for (const h of feed.held) if (h.seq > feed.upTo) screen.term.write(h.data);
    feed.held = [];
    setSize(screen.term.options.fontSize ?? FONT_SIZE.default);
    commit([
      ...tabsRef.current,
      { id, folder: info.folder, label: info.label, shell: info.shell, ended: false, scrolledUp: false, screen },
    ]);
    if (focus || activeRef.current === null) show(id);
  }, []);

  useEffect(() => {
    const offs = [
      api.onConsoleOutput((id, data, seq) => {
        const feed = feeds.current.get(id);
        if (!feed) return;
        if (feed.upTo === Number.POSITIVE_INFINITY) feed.held.push({ data, seq });
        else if (seq > feed.upTo) feed.screen.term.write(data);
      }),
      api.onConsoleExit((id) => {
        const tab = tabsRef.current.find((x) => x.id === id);
        if (!tab) return;
        patch(id, { ended: true });
        tab.screen.term.write("\r\n\x1b[2m[The shell ended. Close this tab.]\x1b[0m\r\n");
      }),
      api.onConsolePlaced((info) => {
        if (info.window === me) void addTab(info, true);
        else if (tabsRef.current.some((x) => x.id === info.id) || adding.current.has(info.id)) removeTab(info.id);
      }),
      api.onConsoleClosed(removeTab),
    ];
    void api.consoleShells().then(setShells).catch(() => {});
    void (async () => {
      const list = await api.consoleList().catch(() => []);
      for (const info of list) if (info.window === me) await addTab(info, false);
      loaded.current = true;
      // Nothing left to show: its terminals went elsewhere while it opened.
      if (tabsRef.current.length === 0) void thisWindow()?.close();
    })();
    return () => offs.forEach((o) => void o.then((f) => f()));
  }, [me, addTab, removeTab]);

  // The shown tab's screen fills the window, and its shell gets this window's size.
  useEffect(() => {
    if (!box.current || !shown) return;
    const undo = fitInto(shown.screen, box.current);
    const { term } = shown.screen;
    if (!shown.ended) void api.consoleResize(shown.id, term.cols, term.rows).catch(() => {});
    return undo;
  }, [shown?.id]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    if (!shown) return;
    void thisWindow()?.setTitle(windowTitle(shown.label ?? t("Home folder"))).catch(() => {});
  }, [shown?.id, shown?.label]); // eslint-disable-line react-hooks/exhaustive-deps

  const sizeNow = () => {
    const term = shown?.screen.term;
    return { cols: term?.cols ?? 100, rows: term?.rows ?? 30 };
  };

  /** A new shell, in the shown tab's folder: a tab here, or a window of its own. */
  async function newTerminal(where: "tab" | "window", shell: string | null = null) {
    setNewMenu(false);
    setError(null);
    const { cols, rows } = sizeNow();
    const window = where === "tab" ? me : newWindowLabel();
    try {
      const folder = shown?.folder ?? null;
      const label = shown?.label ?? null;
      await api.consoleOpen(folder, label, shell, cols, rows, window);
      if (where === "window") await api.consoleWindow(window, windowTitle(label));
    } catch (e) {
      setError(String(e));
    }
  }

  /** Moves a tab: to a terminal window (null: a new one), or to the main window. */
  async function moveTo(id: number, into: string | null | "main") {
    setMoveMenu(null);
    const tab = tabsRef.current.find((x) => x.id === id);
    if (!tab || tab.ended) return;
    try {
      if (into === "main") {
        await api.consolePlace(id, null);
        return;
      }
      const window = into ?? newWindowLabel();
      await api.consolePlace(id, window);
      await api.consoleWindow(window, windowTitle(tab.label));
    } catch (e) {
      setError(String(e));
    }
  }

  async function openMoveMenu() {
    if (moveMenu) return setMoveMenu(null);
    const list = await api.consoleList().catch(() => []);
    setMoveMenu(terminalWindows(list).filter((w) => w.window !== me));
  }

  /** Closes a tab, asking first when its shell runs a program. */
  async function closeTab(id: number, sure = false) {
    setConfirm(null);
    const tab = tabsRef.current.find((x) => x.id === id);
    if (!tab) return;
    if (tab.ended) return removeTab(id);
    if (!sure) {
      const program = await api.consoleBusy(id).catch(() => null);
      if (program) return setConfirm({ id, program });
    }
    void api.consoleClose(id).catch(() => {});
    removeTab(id);
  }

  function step(by: number) {
    const list = tabsRef.current;
    if (list.length < 2) return;
    const at = list.findIndex((x) => x.id === activeRef.current);
    show(list[(at + by + list.length) % list.length].id);
  }

  keyRef.current = (e: KeyboardEvent) => {
    const ctrl = e.ctrlKey || e.metaKey;
    if (!ctrl) return false;
    const k = e.key.toLowerCase();
    if (e.shiftKey && k === "t") void newTerminal("tab");
    else if (e.shiftKey && k === "n") void newTerminal("window");
    else if (e.shiftKey && k === "w" && activeRef.current !== null) void closeTab(activeRef.current);
    else if (e.key === "Tab") step(e.shiftKey ? -1 : 1);
    else if (e.key === "PageDown") step(1);
    else if (e.key === "PageUp") step(-1);
    else return false;
    return true;
  };
  // The same keys when the terminal doesn't have the focus.
  useEffect(() => {
    const down = (e: KeyboardEvent) => {
      if (e.defaultPrevented || (e.target as HTMLElement | null)?.closest?.(".terminal-host")) return;
      if (keyRef.current(e)) e.preventDefault();
    };
    window.addEventListener("keydown", down);
    return () => window.removeEventListener("keydown", down);
  }, []);

  const drag = useTabDrag({
    onOutside: (id) => {
      const tab = tabsRef.current.find((x) => x.id === id);
      if (tab && !tab.ended) void api.consoleDrop(id, windowTitle(tab.label)).catch((e) => setError(String(e)));
    },
    onReorder: (id, over) => commit(reorder(tabsRef.current, (x) => x.id, id, over)),
  });

  const zoom = (by: number) => {
    setFontSize(size + by);
    setSize((s) => Math.min(FONT_SIZE.max, Math.max(FONT_SIZE.min, s + by)));
  };
  const screen = shown?.screen ?? null;

  return (
    <div className="terminal-window terminal-pane">
      <div className="terminal-bar">
        <div className="terminal-tabs" role="tablist" aria-label={t("Terminals")} data-dragging={drag.dragging !== null || undefined}>
          {tabs.map((tab) => (
            <div
              key={tab.id}
              className="terminal-tab"
              data-active={tab.id === active || undefined}
              data-dragging={drag.dragging === tab.id || undefined}
              data-outside={(drag.dragging === tab.id && drag.outside) || undefined}
            >
              <button
                type="button"
                role="tab"
                aria-selected={tab.id === active}
                title={`${name(tab)}${tab.folder ? `\n${tab.folder}` : ""}\n${t("Drag out of the window to move it to another window")}`}
                {...drag.bind(tab.id)}
                onClick={() => show(tab.id)}
                onAuxClick={(e) => e.button === 1 && void closeTab(tab.id)}
              >
                <span className="terminal-dot" data-running={!tab.ended || undefined} aria-hidden="true" />
                <span className="terminal-tab-name">{name(tab)}</span>
                {shells.length > 1 && (
                  <span className="terminal-tab-shell">{shells.find((x) => x.id === tab.shell)?.name ?? tab.shell}</span>
                )}
              </button>
              <button
                type="button"
                className="icon-btn terminal-tab-close"
                aria-label={t("Close {name}", { name: name(tab) })}
                title={t("Close {name}", { name: name(tab) })}
                onClick={() => void closeTab(tab.id)}
              >
                <Icon name="close" />
              </button>
            </div>
          ))}
          <div className="terminal-new">
            <button
              type="button"
              className="icon-btn"
              aria-label={t("New tab")}
              title={t("New tab (Ctrl+Shift+T)")}
              onClick={() => void newTerminal("tab")}
            >
              <Icon name="plus" />
            </button>
            <button
              type="button"
              className="icon-btn terminal-new-more"
              aria-label={t("New terminal in…")}
              title={t("New terminal in…")}
              aria-haspopup="menu"
              aria-expanded={newMenu}
              onClick={() => setNewMenu((m) => !m)}
            >
              <Icon name="chevron" />
            </button>
            {newMenu && <NewMenu shells={shells} onPick={(where, shell) => void newTerminal(where, shell)} onClose={() => setNewMenu(false)} />}
          </div>
        </div>
        <div className="terminal-tools">
          {screen && (
            <>
              <button type="button" className="icon-btn" title={t("Find")} aria-label={t("Find")} aria-pressed={finding} onClick={() => setFinding((f) => !f)}>
                <Icon name="search" />
              </button>
              <button type="button" className="icon-btn" title={t("Copy the selection")} aria-label={t("Copy the selection")} onClick={() => copySelection(screen.term)}>
                <Icon name="copy" />
              </button>
              <button type="button" className="icon-btn" title={t("Clear")} aria-label={t("Clear")} onClick={() => screen.term.clear()}>
                <Icon name="clear" />
              </button>
            </>
          )}
          <div className="terminal-zoom" role="group" aria-label={t("Text size")}>
            <button type="button" className="icon-btn" aria-label={t("Smaller text")} title={t("Smaller text (Ctrl+wheel)")} onClick={() => zoom(-1)}>
              A<sup>−</sup>
            </button>
            <button type="button" className="icon-btn" aria-label={t("Bigger text")} title={t("Bigger text (Ctrl+wheel)")} onClick={() => zoom(1)}>
              A<sup>+</sup>
            </button>
          </div>
          {shown && !shown.ended && (
            <div className="terminal-new">
              <button
                type="button"
                className="icon-btn"
                title={t("Move this terminal to…")}
                aria-label={t("Move this terminal to…")}
                aria-haspopup="menu"
                aria-expanded={moveMenu !== null}
                onClick={() => void openMoveMenu()}
              >
                <Icon name="newWindow" />
              </button>
              {moveMenu && (
                <WindowMenu
                  windows={moveMenu}
                  onPick={(into) => void moveTo(shown.id, into)}
                  main={() => void moveTo(shown.id, "main")}
                  onClose={() => setMoveMenu(null)}
                />
              )}
            </div>
          )}
          <button
            type="button"
            className="icon-btn"
            title={t("Back to the main window, every tab")}
            aria-label={t("Back to the main window, every tab")}
            onClick={() => void thisWindow()?.close()}
          >
            <Icon name="panelWide" />
          </button>
        </div>
      </div>
      {confirm && (
        <div className="terminal-notice warn" role="alert">
          <span>
            {t(
              "{program} is still running in this terminal. {action} ends it, and an update it is making would be cut off.",
              { program: confirm.program, action: t("Closing") },
            )}
          </span>
          <button type="button" className="btn small danger" onClick={() => void closeTab(confirm.id, true)}>
            {t("Close anyway")}
          </button>
          <button type="button" className="btn small" onClick={() => setConfirm(null)}>
            {t("Cancel")}
          </button>
        </div>
      )}
      {error && (
        <div className="terminal-notice error" role="alert">
          <span>{error}</span>
          <button type="button" className="icon-btn" aria-label={t("Dismiss")} onClick={() => setError(null)}>
            <Icon name="close" />
          </button>
        </div>
      )}
      {finding && screen && <FindBar screen={screen} onClose={() => setFinding(false)} />}
      <div className="terminal-stage">
        <div ref={box} className="terminal-box" aria-label={t("Terminal")} />
        {screen && shown?.scrolledUp && (
          <button
            type="button"
            className="terminal-to-bottom"
            onClick={() => {
              screen.term.scrollToBottom();
              screen.term.focus();
            }}
          >
            <Icon name="arrowDown" />
            {t("Newest")}
          </button>
        )}
      </div>
    </div>
  );
}

/** A new terminal: a tab here or a new window, with the default shell or another. */
function NewMenu({
  shells,
  onPick,
  onClose,
}: {
  shells: ShellChoice[];
  onPick: (where: "tab" | "window", shell: string | null) => void;
  onClose: () => void;
}) {
  const t = useT();
  const ref = useRef<HTMLDivElement>(null);
  useMenuClose(ref, onClose);
  return (
    <div ref={ref} className="terminal-menu" role="menu">
      <button type="button" role="menuitem" onClick={() => onPick("tab", null)}>
        <Icon name="tab" />
        <span className="terminal-menu-label">{t("New tab")}</span>
        <kbd>Ctrl+Shift+T</kbd>
      </button>
      <button type="button" role="menuitem" onClick={() => onPick("window", null)}>
        <Icon name="newWindow" />
        <span className="terminal-menu-label">{t("New window")}</span>
        <kbd>Ctrl+Shift+N</kbd>
      </button>
      {shells.length > 1 && <div className="terminal-menu-head">{t("New tab with")}</div>}
      {shells.length > 1 &&
        shells.map((s) => (
          <button key={s.id} type="button" role="menuitem" onClick={() => onPick("tab", s.id)}>
            <Icon name="terminal" />
            {s.name}
          </button>
        ))}
    </div>
  );
}

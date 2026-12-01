// Dragging terminal tabs, as in a browser: along the strip to change their
// order, or out of the window to put the shell in another window (the one
// let go over) or a new one. Pointer events, because the app's windows
// take file drops, which turns off HTML drag and drop on Windows.

import { useRef, useState } from "react";
import type React from "react";

/** How far the pointer moves before a press on a tab becomes a drag. */
const START_PX = 6;

type Press = { key: number; x: number; y: number; moving: boolean };

export type TabDragEvents = {
  /** Let go of outside the window. */
  onOutside: (key: number) => void;
  /** Let go of over another tab of the strip: `key` goes to `over`'s place. */
  onReorder?: (key: number, over: number) => void;
};

/** The tab being dragged, and the handlers each tab's button takes. */
export function useTabDrag(events: TabDragEvents) {
  const press = useRef<Press | null>(null);
  const moved = useRef(false);
  const [dragging, setDragging] = useState<number | null>(null);
  const [outside, setOutside] = useState(false);

  const isOutside = (e: React.PointerEvent) =>
    e.clientX < 0 || e.clientY < 0 || e.clientX >= window.innerWidth || e.clientY >= window.innerHeight;

  const tabUnder = (e: React.PointerEvent): number | null => {
    const el = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>("[data-tab-key]");
    const key = el ? Number(el.dataset.tabKey) : NaN;
    return Number.isFinite(key) ? key : null;
  };

  const end = () => {
    press.current = null;
    setDragging(null);
    setOutside(false);
  };

  const bind = (key: number) => ({
    "data-tab-key": key,
    onPointerDown: (e: React.PointerEvent<HTMLElement>) => {
      if (e.button !== 0) return;
      press.current = { key, x: e.clientX, y: e.clientY, moving: false };
      moved.current = false;
    },
    onPointerMove: (e: React.PointerEvent<HTMLElement>) => {
      const p = press.current;
      if (!p || p.key !== key) return;
      if (!p.moving) {
        if (Math.hypot(e.clientX - p.x, e.clientY - p.y) < START_PX) return;
        p.moving = true;
        moved.current = true;
        // Keeps the pointer's events coming once it leaves the window.
        e.currentTarget.setPointerCapture(e.pointerId);
        setDragging(key);
      }
      setOutside(isOutside(e));
    },
    onPointerUp: (e: React.PointerEvent<HTMLElement>) => {
      const p = press.current;
      if (!p || p.key !== key || !p.moving) {
        press.current = null;
        return;
      }
      if (isOutside(e)) events.onOutside(key);
      else {
        const over = tabUnder(e);
        if (over !== null && over !== key) events.onReorder?.(key, over);
      }
      end();
    },
    onPointerCancel: end,
    onLostPointerCapture: () => press.current?.moving && end(),
    // A drag is not a click.
    onClickCapture: (e: React.MouseEvent) => {
      if (moved.current) {
        e.preventDefault();
        e.stopPropagation();
        moved.current = false;
      }
    },
  });

  return { bind, dragging, outside };
}

/** `list` with the item whose key is `key` moved to the place of `over`. */
export function reorder<T>(list: T[], keyOf: (item: T) => number, key: number, over: number): T[] {
  const from = list.findIndex((i) => keyOf(i) === key);
  const to = list.findIndex((i) => keyOf(i) === over);
  if (from < 0 || to < 0 || from === to) return list;
  const next = [...list];
  const [item] = next.splice(from, 1);
  next.splice(to, 0, item);
  return next;
}

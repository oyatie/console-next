// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useEffectEvent, useLayoutEffect, useRef, useState, type FocusEvent, type RefObject } from "react";

const gridViewport = (grid: HTMLDivElement) => {
  let scroller: HTMLElement | null = grid.parentElement;
  while (scroller && !(scroller.scrollHeight > scroller.clientHeight && /auto|scroll/.test(getComputedStyle(scroller).overflowY))) scroller = scroller.parentElement;
  const padding = getComputedStyle(scroller ?? document.documentElement);
  const top = (scroller ? Math.max(0, scroller.getBoundingClientRect().top + scroller.clientTop) : 0) + (parseFloat(padding.scrollPaddingTop) || 0);
  const bottom = (scroller ? Math.min(window.innerHeight, scroller.getBoundingClientRect().top + scroller.clientTop + scroller.clientHeight) : window.innerHeight) - (parseFloat(padding.scrollPaddingBottom) || 0);
  const rowsTop = grid.getBoundingClientRect().top + grid.clientTop + (grid.firstElementChild?.firstElementChild?.getBoundingClientRect().height ?? 0);
  return { scroller: scroller ?? window, top, bottom: bottom - (grid.querySelector<HTMLElement>(':scope > [role="status"]')?.offsetHeight ?? 0), rowsTop };
};

function rowsInViewport(view: ReturnType<typeof gridViewport>, height: number, minimum: number) {
  return Math.max(minimum, Math.ceil((view.bottom - view.top) / height) + 1);
}

export function gridPageStep(grid: HTMLDivElement, minimum: number) {
  const height = parseFloat(getComputedStyle(grid).getPropertyValue("--row-h"));
  return Math.max(1, rowsInViewport(gridViewport(grid), height, minimum) - 1);
}

/** The rows in and near the view; the caller draws the active row besides them, wherever the list is scrolled. */
export function useGridWindow(gridRef: RefObject<HTMLDivElement | null>, count: number, minimum: number, overscan: number, activeRow: number | null) {
  const [rowHeight, setRowHeight] = useState(1), [scrollTop, setScrollTop] = useState(0);
  const [viewportRows, setViewportRows] = useState(minimum);
  const windowSize = viewportRows + overscan;
  const first = Math.max(0, Math.min(count - windowSize, Math.floor(scrollTop / rowHeight) - Math.floor(overscan / 2)));
  const last = Math.min(count, first + windowSize);
  /** Whether the active row was in view last: it is kept there when the list or the page changes its size. */
  const inView = useRef(false);

  const place = (grid: HTMLDivElement) => {
    const height = parseFloat(getComputedStyle(grid).getPropertyValue("--row-h")), view = gridViewport(grid);
    return { ...view, height, cellTop: view.rowsTop + (activeRow ?? 0) * height };
  };
  /** Scrolls the active row into view. */
  const reveal = () => {
    if (!gridRef.current || activeRow === null) return;
    const { scroller, top, bottom, rowsTop, height, cellTop } = place(gridRef.current);
    const delta = cellTop < top ? cellTop - top : Math.max(0, cellTop + height - bottom);
    if (delta) scroller.scrollBy({ top: delta, behavior: "instant" });
    inView.current = true;
    setScrollTop(Math.max(0, top - rowsTop + delta));
  };
  const measure = useEffectEvent((resized: boolean) => {
    const grid = gridRef.current;
    if (!grid) return;
    if (resized && inView.current && document.activeElement !== grid && grid.contains(document.activeElement)) reveal();
    const view = place(grid);
    inView.current = activeRow !== null && view.cellTop < view.bottom && view.cellTop + view.height > view.top;
    setRowHeight(view.height);
    setScrollTop(Math.max(0, Math.min(count * view.height, view.top - view.rowsTop)));
    setViewportRows(rowsInViewport(view, view.height, minimum));
  });
  useLayoutEffect(() => {
    const onScroll = () => measure(false), onResize = () => measure(true);
    const observer = new ResizeObserver(onResize);
    observer.observe(gridRef.current!.firstElementChild!.firstElementChild!);
    observer.observe(gridRef.current!.parentElement!);
    // Scroll does not bubble; capture also observes the document and any scrollable ancestor.
    window.addEventListener("scroll", onScroll, { passive: true, capture: true });
    window.addEventListener("resize", onResize);
    return () => {
      observer.disconnect();
      window.removeEventListener("scroll", onScroll, true);
      window.removeEventListener("resize", onResize);
    };
  }, [gridRef]);
  // More rows or fewer, taller ones or another order can move the active cell out of view, as a resize can.
  useLayoutEffect(() => measure(true), [count, minimum, rowHeight, activeRow]);

  return { first, last, rowHeight, reveal };
}

/**
 * Keeps the keys with the grid while its list changes: with the active cell, and where its row has gone (an undo, a filter)
 * with the grid itself, in no cell. Its handlers go on the grid: the browser says nothing when a focused row is taken away.
 * Another window takes the keys and gives them back to the same element, which is no leaving.
 */
export function useKeptFocus(gridRef: RefObject<HTMLElement | null>, input: RefObject<HTMLElement | null>) {
  const held = useRef(false);
  const take = () => {
    held.current = true;
    // WebKit scrolls all the same while a layout is waiting: reading one does it first.
    gridRef.current?.getBoundingClientRect();
    (input.current ?? gridRef.current)?.focus({ preventScroll: true });
  };
  useLayoutEffect(() => {
    if (held.current && (document.activeElement === document.body || document.activeElement === gridRef.current)) take();
  });
  useEffect(() => {
    // A press on what only holds the grid (its scroll bar, the space under a short list) takes the keys from nothing.
    const press = (e: MouseEvent) => {
      const on = e.target as Node, grid = gridRef.current;
      if (grid && on !== grid && on.contains(grid) && grid.contains(document.activeElement)) e.preventDefault();
    };
    window.addEventListener("mousedown", press);
    return () => window.removeEventListener("mousedown", press);
  }, [gridRef]);
  return {
    take,
    /** A press brings the keys, and does not say in which cell. */
    onMouseDown: () => void (held.current = true),
    /** Says whether the grid had the keys already, or a press brings them. */
    onFocus: () => {
      const had = held.current;
      held.current = true;
      return had;
    },
    onBlur: (e: FocusEvent) => void (held.current &&= document.activeElement === e.target || e.currentTarget.contains(e.relatedTarget)),
  };
}

/** A paste goes to the text selection, which can lie in another person's cell: only the focus says whose it is. */
export function usePasteOn(gridRef: RefObject<HTMLElement | null>, input: RefObject<HTMLElement | null>, onPaste: (e: ClipboardEvent) => void) {
  const run = useEffectEvent((e: ClipboardEvent) => document.activeElement === (input.current ?? gridRef.current) && onPaste(e));
  useEffect(() => {
    const listen = (e: ClipboardEvent) => void run(e);
    window.addEventListener("paste", listen);
    return () => window.removeEventListener("paste", listen);
  }, []);
}

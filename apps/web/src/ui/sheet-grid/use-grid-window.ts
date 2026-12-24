// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffectEvent, useLayoutEffect, useRef, useState, type RefObject } from "react";

export const gridViewport = (grid: HTMLDivElement) => {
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

export function useGridWindow(
  gridRef: RefObject<HTMLDivElement | null>, count: number, minimum: number, overscan: number, activeRow: number | null, typing: boolean,
  onViewport: (top: number, bottom: number) => void,
) {
  const [rowHeight, setRowHeight] = useState(1), [scrollTop, setScrollTop] = useState(0);
  const [viewportRows, setViewportRows] = useState(minimum);
  const windowSize = viewportRows + overscan;
  const scrolled = Math.max(0, Math.min(count - windowSize, Math.floor(scrollTop / rowHeight) - Math.floor(overscan / 2)));
  // Rows that come in above can push the row being typed in out of the window: it stays drawn, for its text goes with it.
  const out = typing && activeRow !== null && (activeRow < scrolled || activeRow >= scrolled + windowSize);
  const first = out ? Math.max(0, Math.min(count - windowSize, activeRow - Math.floor(overscan / 2))) : scrolled;
  const last = Math.min(count, first + windowSize);

  const onScroll = useEffectEvent((minimumRows: number, rowCount: number, resized = false) => {
    const grid = gridRef.current;
    if (!grid) return;
    const height = parseFloat(getComputedStyle(grid).getPropertyValue("--row-h"));
    const { scroller, top, bottom, rowsTop } = gridViewport(grid);
    if (resized && activeRow !== null && grid.contains(document.activeElement) && document.activeElement !== grid) {
      const cellTop = rowsTop + activeRow * height;
      const delta = cellTop < top ? cellTop - top : Math.max(0, cellTop + height - bottom);
      if (delta) scroller.scrollBy({ top: delta, behavior: "instant" });
    }
    const next = gridViewport(grid);
    onViewport(next.top, next.bottom);
    setRowHeight(height);
    setScrollTop(Math.max(0, Math.min(rowCount * height, next.top - next.rowsTop)));
    setViewportRows(rowsInViewport(next, height, minimumRows));
  });
  useLayoutEffect(() => {
    const update = () => onScroll(minimum, count);
    const onResize = () => onScroll(minimum, count, true);
    // More rows or fewer can move the focused cell out of view, as a resize can.
    onResize();
    const observer = new ResizeObserver(onResize);
    observer.observe(gridRef.current!.firstElementChild!.firstElementChild!);
    observer.observe(gridRef.current!.parentElement!);
    // Scroll does not bubble; capture also observes the document and any scrollable ancestor.
    window.addEventListener("scroll", update, { passive: true, capture: true });
    window.addEventListener("resize", onResize);
    return () => {
      observer.disconnect();
      window.removeEventListener("scroll", update, true);
      window.removeEventListener("resize", onResize);
    };
  }, [gridRef, minimum, count]);

  return { first, last, rowHeight, setScrollTop };
}

/** The row under the focus may leave the list (an undo, a filter): the keys stay in the grid, on the row now in its place. Its handlers go on the grid: the browser says nothing when a focused row is taken away. */
export function useKeptFocus(gridRef: RefObject<HTMLElement | null>, input: RefObject<HTMLElement | null>) {
  const focused = useRef(false), parking = useRef(false);
  /** The keys stay with the grid and in no cell: letters go to nobody until a cell is chosen. */
  const park = () => {
    parking.current = true;
    gridRef.current?.focus({ preventScroll: true });
    parking.current = false;
  };
  useLayoutEffect(() => {
    if (!focused.current || document.activeElement !== document.body) return;
    if (input.current) input.current.focus({ preventScroll: true });
    else park();
  });
  return { onFocus: () => void (focused.current = true), onBlur: () => void (focused.current = false), park, parking };
}

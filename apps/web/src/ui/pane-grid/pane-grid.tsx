// SPDX-License-Identifier: LicenseRef-Proprietary
import { useCallback, useEffect, useImperativeHandle, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { hasUnsavedInput } from "../../experience/dirty-guard";
import { isTick } from "../../lib/editable";
import { isImeKey } from "../../lib/pure/ime";
import { popupOpen } from "../../lib/pure/popup";
import { ROW_SELECTOR } from "../../lib/pure/row-selector";
import { onUserInput } from "../../lib/react/announce";
import { editable, FOCUS_SETTLE_MS, rowStep } from "../long-table/row-keys";
import { PaneSplitter, SidePane, type LeavePane, type SidePaneSpec } from "./pane-grid-side";
import s from "./pane-grid.module.css";

const rowElOf = (el: EventTarget | null) => (el instanceof Element ? el.closest<HTMLElement>(ROW_SELECTOR) : null);
const rowKeyOf = (el: Element | null) => el?.getAttribute("data-row-id") ?? el?.getAttribute("data-id") ?? null;
const NESTED_CONTROL =
  'input, select, textarea, button, a[href], summary, [contenteditable]:not([contenteditable="false"]), [role="radio"], [role="radiogroup"], [role="checkbox"], [role="switch"], [role="slider"], [role="spinbutton"], [role="textbox"], [role="combobox"], [role="listbox"], [role="menu"], [role="menuitem"], [role="tab"], [role="button"], [role="link"]';

/** Filled operational pane title bar (`--surface-2`, `1px` `--border` bottom rule) with title, meta, and actions. */
export function PaneHead({
  title,
  meta,
  actions,
  level = 2,
  titleId,
  titleRef,
}: {
  /** Heading label of the pane. */
  title: ReactNode;
  /** Secondary contextual fact shown inline after `title` (for example period or item reference). */
  meta?: ReactNode;
  /** Trailing action controls aligned to the inline end of the bar. */
  actions?: ReactNode;
  /** Heading level (`2` for top-level panes, `3` inside nested sections). */
  level?: 2 | 3;
  /** Optional id attached to the heading element for aria-labelledby wiring. */
  titleId?: string;
  /** Optional ref attached to the heading element for programmatic focus. */
  titleRef?: RefObject<HTMLHeadingElement | null>;
}) {
  const Heading = level === 3 ? "h3" : "h2";
  return (
    <header className={s.paneHead}>
      <div className={s.paneTitleGroup}>
        <Heading id={titleId} ref={titleRef} tabIndex={titleRef ? -1 : undefined} className={s.paneTitle}>
          {title}
        </Heading>
        {meta != null ? <bdi className={s.paneMeta}>{meta}</bdi> : null}
      </div>
      {actions != null ? <div className={s.paneActions}>{actions}</div> : null}
    </header>
  );
}

/**
 * Rule-divided multi-pane workspace grid (`start` rail, `main` region, optional `bottom` strip/bands, and resizable
 * `record` / `related` side panes with keyboard resize, Escape dismissal, and single-pane phone navigation).
 */
export function PaneGrid({
  start,
  startWidth,
  main,
  bottom,
  record,
  related,
  full,
  onFull,
  onSelect,
  onOpen,
}: {
  /** Optional inline-start pane (filter rail, document metadata, or settings view list). */
  start?: ReactNode;
  /** Optional CSS length override for the inline-start pane width (`--pane-start-w`, default `220px`). */
  startWidth?: string;
  /** Primary center region (table, grid, or document body). */
  main: ReactNode;
  /** Optional lower pane directly beneath `main` inside the center column. */
  bottom?: ReactNode;
  /** Optional primary detail or decision pane on the inline end. */
  record?: SidePaneSpec | false | "" | null;
  /** Optional secondary related-record pane beside `record`. */
  related?: SidePaneSpec | false | "" | null;
  /** Whether the active side pane expands across the workspace on tablet/desk widths. */
  full?: boolean;
  /** Toggle handler for full-pane mode. */
  onFull?: (on: boolean) => void;
  /** Row selection callback invoked when row focus settles while `record` is open. */
  onSelect?: (id: string) => void;
  /** Row activation callback invoked on `Enter` when `record` already shows the focused row. */
  onOpen?: (id: string) => void;
}) {
  const rootRef = useRef<HTMLDivElement>(null);
  const centerRef = useRef<HTMLDivElement>(null);
  const recordRef = useRef<HTMLElement>(null);
  const relatedRef = useRef<HTMLElement>(null);
  const restoreRef = useRef<(() => HTMLElement | null | undefined) | null>(null);
  const clearRestoreFrameRef = useRef<number | undefined>(undefined);
  const settleRef = useRef<ReturnType<typeof setTimeout>>(undefined);
  const openRecord = record || undefined;
  const openRelated = openRecord && related ? related : undefined;
  const depth = openRelated ? 2 : openRecord ? 1 : 0;
  const closingKey = openRelated ? `related:${openRelated.id}` : openRecord ? `record:${openRecord.id}` : null;
  // The unsaved warning belongs to the pane Escape would close; once that pane changes or closes, it is withdrawn.
  const [armedFor, setArmedFor] = useState<string | null>(null);
  if (armedFor && armedFor !== closingKey) setArmedFor(null);
  // The warning a click withdrew: withdrawn before the click's own handler runs, it still counts for that handler.
  const clickedRef = useRef<string | null>(null);
  const prevDepthRef = useRef(depth);
  const liveRef = useRef({ openRecord, openRelated, full, onFull, onSelect, onOpen, depth, closingKey, armedFor });
  useLayoutEffect(() => {
    liveRef.current = { openRecord, openRelated, full, onFull, onSelect, onOpen, depth, closingKey, armedFor };
  });

  useLayoutEffect(() => {
    const root = rootRef.current;
    if (!root) return;
    if (startWidth) root.style.setProperty("--pane-start-w", startWidth);
    else root.style.removeProperty("--pane-start-w");
  }, [startWidth]);

  const closePane = useCallback((pane: SidePaneSpec) => {
    clearTimeout(settleRef.current);
    if (clearRestoreFrameRef.current !== undefined) cancelAnimationFrame(clearRestoreFrameRef.current);
    const fromDepth = liveRef.current.depth;
    restoreRef.current = pane.returnFocus ?? null;
    pane.onClose();
    clearRestoreFrameRef.current = requestAnimationFrame(() => {
      clearRestoreFrameRef.current = undefined;
      if (liveRef.current.depth >= fromDepth) restoreRef.current = null;
    });
  }, []);

  useEffect(
    () => () => {
      if (clearRestoreFrameRef.current !== undefined) cancelAnimationFrame(clearRestoreFrameRef.current);
    },
    [],
  );

  useEffect(() => {
    const center = centerRef.current;
    if (!center) return;
    const clearSettle = () => {
      clearTimeout(settleRef.current);
      settleRef.current = undefined;
    };
    const onFocusIn = (e: FocusEvent) => {
      clearSettle();
      const row = rowElOf(e.target);
      if (row?.closest('[role="tree"]')) return;
      if (e.target instanceof Element && e.target.closest(NESTED_CONTROL) && e.target !== row) return;
      const id = rowKeyOf(row);
      if (!id) return;
      settleRef.current = setTimeout(() => {
        settleRef.current = undefined;
        const openId = liveRef.current.openRecord?.id;
        if (openId && id !== openId) liveRef.current.onSelect?.(id);
      }, FOCUS_SETTLE_MS);
    };
    const onFocusOut = (e: FocusEvent) => {
      if (!(e.relatedTarget instanceof Node) || !center.contains(e.relatedTarget)) {
        clearSettle();
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.defaultPrevented || isImeKey(e) || e.altKey || e.ctrlKey || e.metaKey || editable(e.target)) return;
      const currentRow = rowElOf(e.target);
      const currentId = rowKeyOf(currentRow);
      if (!currentRow || !currentId || currentRow.closest('[role="grid"], [role="tree"]')) return;
      const { openRecord: rec, onSelect: pick, onOpen: expand } = liveRef.current;
      const openId = rec?.id;
      if (e.key === "Enter" && e.target === currentRow && (pick || expand)) {
        if (currentRow.tagName === "BUTTON" && (!openId || openId !== currentId)) return;
        e.preventDefault();
        if (openId === currentId && expand) expand(currentId);
        else pick?.(currentId);
        return;
      }
      if (e.shiftKey) return;
      if (
        e.target instanceof Element &&
        (e.target !== currentRow
          ? e.target.closest(NESTED_CONTROL)
          : e.target instanceof HTMLInputElement && e.target.type === "radio")
      ) {
        return;
      }
      const step = rowStep(e);
      if (!step) return;
      const rows = [...center.querySelectorAll<HTMLElement>(ROW_SELECTOR)].filter(
        r => r.getClientRects().length > 0 && !r.closest('[role="grid"], [role="tree"]'),
      );
      const next = rows[rows.indexOf(currentRow) + step];
      if (next) {
        e.preventDefault();
        next.focus();
        next.scrollIntoView({ block: "nearest" });
      }
    };
    center.addEventListener("focusin", onFocusIn);
    center.addEventListener("focusout", onFocusOut);
    center.addEventListener("keydown", onKeyDown);
    return () => {
      clearSettle();
      center.removeEventListener("focusin", onFocusIn);
      center.removeEventListener("focusout", onFocusOut);
      center.removeEventListener("keydown", onKeyDown);
    };
  }, []);

  useImperativeHandle(openRecord?.leaveRef, (): LeavePane => go => {
    const { closingKey: closing, armedFor: warned } = liveRef.current;
    const typed = [recordRef.current, relatedRef.current].some(pane => pane && hasUnsavedInput(pane));
    if (typed && closing !== (warned ?? clickedRef.current)) setArmedFor(closing);
    else go();
  }, []);

  useEffect(() => {
    const root = rootRef.current;
    if (!root) return;
    // Any other key, click or input may change what the warning was about, so the next Escape asks again.
    const disarm = (e?: Event) => {
      clickedRef.current = e?.type === "click" ? liveRef.current.armedFor : null;
      setArmedFor(null);
    };
    const onKeyDown = (e: KeyboardEvent) => {
      const { openRecord: rec, openRelated: rel, full: isFull, onFull: setFull, closingKey: closing, armedFor: warned } = liveRef.current;
      // Enter and Space press a control: the click they make withdraws it, after its handler was asked.
      if (e.key === "Enter" || e.key === " ") return void (clickedRef.current = null);
      if (e.key !== "Escape") return disarm();
      if (e.defaultPrevented || isImeKey(e) || e.altKey || e.ctrlKey || e.metaKey) return;
      if ((!rel && !rec) || editable(e.target)) return;
      if (
        e.target instanceof Element &&
        (e.target.closest('[role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"], [data-sheet-layer], [data-escape-scope]') || popupOpen(e.target))
      ) {
        return;
      }
      if (document.querySelector('[role="dialog"][aria-modal="true"], [role="alertdialog"], dialog[open]')) return;
      const activePane = rel ? relatedRef.current : recordRef.current;
      if (activePane?.querySelector('[data-escape-scope][aria-busy="true"]')) return;
      e.preventDefault();
      e.stopPropagation();
      // A key held down is one press.
      if (e.repeat) return;
      if (isFull && setFull && !window.matchMedia("(max-width: 767px)").matches) setFull(false);
      else if (!warned && activePane && hasUnsavedInput(activePane)) setArmedFor(closing);
      else closePane((rel ?? rec)!);
    };
    root.addEventListener("keydown", onKeyDown, true);
    // On the page: a control outside the grid (a figure above it) can leave the record too.
    // A tick is left to its change (onChangeCapture below), as every other field is: this comes before the field's own
    // handler, and drawing in between would put the field back to its old value.
    const onClick = (e: Event) => {
      if (!isTick(e.target)) disarm(e);
    };
    document.addEventListener("click", onClick, true);
    return () => {
      root.removeEventListener("keydown", onKeyDown, true);
      document.removeEventListener("click", onClick, true);
    };
  }, [closePane]);

  useEffect(() => {
    const prevDepth = prevDepthRef.current;
    prevDepthRef.current = depth;
    const fn = restoreRef.current;
    if (!fn || depth >= prevDepth) {
      restoreRef.current = null;
      return;
    }
    let waits = 60, frame = 0, unlisten: (() => void) | undefined;
    const stop = () => {
      cancelAnimationFrame(frame);
      unlisten?.();
    };
    // What takes the focus back can still be on its way (a record that full screen hid is read only now): it is waited for
    // about a second, or until the next key or press.
    const land = () => {
      restoreRef.current = null;
      const active = document.activeElement;
      if (active instanceof Element && active.isConnected && active !== document.body && active !== document.documentElement) {
        return stop();
      }
      const target = fn();
      if (target || !--waits) {
        stop();
        target?.focus();
        return;
      }
      unlisten ??= onUserInput(stop);
      frame = requestAnimationFrame(land);
    };
    frame = requestAnimationFrame(land);
    return stop;
  }, [depth]);

  return (
    <div
      ref={rootRef}
      className={s.grid}
      onChangeCapture={e => {
        if (!isTick(e.target) && ![recordRef.current, relatedRef.current].some(pane => pane?.contains(e.target as Node))) return;
        clickedRef.current = null;
        setArmedFor(null);
      }}
      data-pane-grid=""
      data-depth={depth}
      data-full={(full && depth > 0) || undefined}
    >
      {start != null ? <div className={s.start}>{start}</div> : null}
      <div ref={centerRef} className={s.center}>
        <div className={s.main}>{main}</div>
        {bottom != null ? <div className={s.bottom}>{bottom}</div> : null}
      </div>
      {openRecord ? (
        <>
          <PaneSplitter kind="record" container={rootRef} pane={recordRef} />
          <SidePane
            kind="record"
            pane={openRecord}
            paneRef={recordRef}
            centerRef={centerRef}
            full={full}
            onFull={!openRelated ? onFull : undefined}
            onCloseRequest={closePane}
            armed={Boolean(armedFor) && !openRelated}
          />
        </>
      ) : null}
      {openRelated ? (
        <>
          <PaneSplitter kind="related" container={rootRef} pane={relatedRef} />
          <SidePane
            kind="related"
            pane={openRelated}
            paneRef={relatedRef}
            centerRef={centerRef}
            full={full}
            onFull={onFull}
            onCloseRequest={closePane}
            armed={Boolean(armedFor)}
          />
        </>
      ) : null}
    </div>
  );
}

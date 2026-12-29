// SPDX-License-Identifier: LicenseRef-Proprietary
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
  type RefObject,
} from "react";
import { ArrowLeft, ExternalLink, Maximize2, Minimize2, X } from "lucide-react";
import { t } from "@console/i18n";
import { isImeKey } from "../../lib/pure/ime";
import { Button, IconButton } from "../button/button-base";
import { useMountFocus } from "../page/use-mount-focus";
import { SidePanelReadContext } from "../side-panel/read-context";
import { openWorkspaceTab, type OpenTabPayload } from "../workspace-tabs/open-tab";
import s from "./pane-grid.module.css";

type SideKind = "record" | "related";

export type SidePaneSpec = {
  id: string;
  label: string;
  title?: ReactNode;
  meta?: ReactNode;
  openInTab?: OpenTabPayload;
  actions?: ReactNode;
  closeLabel?: string;
  onClose: () => void;
  returnFocus?: () => HTMLElement | null | undefined;
  /** A task opened from elsewhere on the page (a save), not the row the list is on: its title takes the focus, and its end gives it back. */
  takesFocus?: boolean;
  footer?: ReactNode;
  /**
   * Set by the grid while the pane is open: runs a change that would put another record here, or none. With typed input
   * in the pane the first press only says so, as Escape does, and the next one goes on.
   */
  leaveRef?: RefObject<LeavePane | null>;
  children: ReactNode;
};
export type LeavePane = (go: () => void) => void;

function setSideWidth(el: HTMLElement, kind: SideKind, width?: number) {
  const prop = kind === "related" ? "--pane-related-w" : "--pane-record-w";
  if (width === undefined) el.style.removeProperty(prop);
  else el.style.setProperty(prop, `${width}px`);
}

export function PaneSplitter({
  kind,
  container,
  pane,
}: {
  kind: SideKind;
  container: RefObject<HTMLDivElement | null>;
  pane: RefObject<HTMLElement | null>;
}) {
  const maxPct = kind === "related" ? 50 : 55;
  const minW = kind === "related" ? 260 : 280;
  const [pct, setPct] = useState(50);
  const apply = (raw: number) => {
    const root = container.current;
    if (!root) return;
    const total = root.getBoundingClientRect().width || 1200;
    const maxW = Math.max(minW, Math.floor((total * maxPct) / 100));
    const clamped = Math.max(minW, Math.min(maxW, Math.round(raw)));
    setSideWidth(root, kind, clamped);
    setPct(Math.max(20, Math.min(maxPct, Math.round((clamped / total) * 100))));
  };
  const onPointerDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (e.button !== 0 || !pane.current) return;
    e.preventDefault();
    const startX = e.clientX;
    const startW = pane.current.getBoundingClientRect().width;
    const onMove = (ev: PointerEvent) => apply(startW + (startX - ev.clientX));
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
  };
  const onKeyDown = (e: ReactKeyboardEvent<HTMLDivElement>) => {
    if (isImeKey(e)) return;
    if (e.key === "Home" && container.current) {
      e.preventDefault();
      setSideWidth(container.current, kind, undefined);
      setPct(50);
      return;
    }
    if ((e.key === "ArrowLeft" || e.key === "ArrowRight") && pane.current) {
      e.preventDefault();
      apply(pane.current.getBoundingClientRect().width + (e.key === "ArrowLeft" ? 24 : -24));
    }
  };
  return (
    <div
      role="separator"
      tabIndex={0}
      aria-orientation="vertical"
      aria-label={t("common.resizeColumn")}
      aria-valuemin={20}
      aria-valuemax={maxPct}
      aria-valuenow={pct}
      className={s.splitter}
      onPointerDown={onPointerDown}
      onKeyDown={onKeyDown}
    />
  );
}

/** One column shows the pane in place of the list, and the page scrolls instead of the pane's body. */
const inPlaceOf = (center: HTMLElement | null) => center !== null && getComputedStyle(center).display === "none";

export function SidePane({
  kind,
  pane,
  paneRef,
  centerRef,
  full,
  onFull,
  onCloseRequest,
  armed,
}: {
  kind: SideKind;
  pane: SidePaneSpec;
  paneRef: RefObject<HTMLElement | null>;
  centerRef: RefObject<HTMLDivElement | null>;
  full?: boolean;
  onFull?: (on: boolean) => void;
  onCloseRequest: (pane: SidePaneSpec) => void;
  /** Escape, or a press that leaves the record, found unsaved input here: the pane says so, and the next one goes on. */
  armed?: boolean;
}) {
  const backRef = useRef<HTMLButtonElement>(null);
  const closeRef = useRef<HTMLButtonElement>(null);
  const titleRef = useRef<HTMLHeadingElement>(null);
  const bodyRef = useRef<HTMLDivElement>(null);
  const closeLabel = pane.closeLabel ?? t(kind === "related" ? "common.closeRelated" : "common.closePanel");

  // Another record opens at its top: kept at the last one's offset, it is clamped part-way down and its controls
  // move under the pointer as its reads land and its height changes.
  useLayoutEffect(() => {
    if (bodyRef.current) bodyRef.current.scrollTop = 0;
    const el = paneRef.current;
    if (el && inPlaceOf(centerRef.current) && el.getBoundingClientRect().top < 0) el.scrollIntoView({ block: "start" });
    // The record shown is the trigger, before it paints.
    // oxlint-disable-next-line react/exhaustive-effect-dependencies
  }, [pane.id, paneRef, centerRef]);

  useMountFocus(pane.id, () => {
    if (pane.takesFocus) return titleRef.current;
    if (!inPlaceOf(centerRef.current) && kind !== "related") return null;
    return backRef.current && getComputedStyle(backRef.current).display !== "none"
      ? backRef.current
      : titleRef.current ?? closeRef.current;
  }, pane.takesFocus ? paneRef : undefined, pane.takesFocus ? () => pane.returnFocus?.() ?? null : undefined);

  // A turn of the device can stop drawing the control that has focus (the way back is drawn at one column only, the
  // close button beside the list only): the browser then drops focus to the page, so it moves to the title, drawn at every width.
  useEffect(() => {
    const el = paneRef.current;
    if (!el) return;
    const keepFocus = (e: FocusEvent) => {
      const left = e.target;
      if (e.relatedTarget || !(left instanceof Element) || !left.isConnected || left.getClientRects().length) return;
      if (titleRef.current?.getClientRects().length) titleRef.current.focus({ preventScroll: true });
    };
    el.addEventListener("focusout", keepFocus);
    return () => el.removeEventListener("focusout", keepFocus);
  }, [paneRef]);

  return (
    <aside ref={paneRef} className={s[kind]} aria-label={pane.label} data-pane={kind}>
      <header className={s.paneHead}>
        <Button ref={backRef} variant="ghost" size="sm" className={s.back} onClick={() => onCloseRequest(pane)}>
          <ArrowLeft size={14} aria-hidden="true" />
          {t("common.back")}
        </Button>
        <div className={s.paneTitleGroup}>
          <h2 ref={titleRef} tabIndex={-1} className={s.paneTitle}>
            {pane.title ?? pane.label}
          </h2>
          {pane.meta != null ? <bdi className={s.paneMeta}>{pane.meta}</bdi> : null}
        </div>
        <div className={s.paneActions}>
          {pane.openInTab ? (
            <Button size="sm" onClick={() => openWorkspaceTab(pane.openInTab!)}>
              <ExternalLink size={12} aria-hidden="true" />
              {t("uiFlexibleColumns.openInTab")}
            </Button>
          ) : null}
          {pane.actions}
          {onFull ? (
            <IconButton
              size="sm"
              className={s.fullBtn}
              label={t("uiFlexibleColumns.full")}
              aria-pressed={Boolean(full)}
              onClick={() => onFull(!full)}
            >
              {full ? <Minimize2 size={14} aria-hidden="true" /> : <Maximize2 size={14} aria-hidden="true" />}
            </IconButton>
          ) : null}
          <IconButton ref={closeRef} size="sm" className={s.closeBtn} label={closeLabel} onClick={() => onCloseRequest(pane)}>
            <X size={14} aria-hidden="true" />
          </IconButton>
        </div>
      </header>
      <SidePanelReadContext value={true}>
        {/* The router restores a scroll position by this id, else by the element's place in the page: one record's
            position is never put on the next record shown in the same place. */}
        {/* oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- Scrollable read content must be keyboard reachable (WCAG 2.1.1). */}
        <div ref={bodyRef} className={s.paneBody} tabIndex={0} data-scroll-restoration-id={`${kind}-pane-${pane.id}`}>
          {pane.children}
        </div>
      </SidePanelReadContext>
      {pane.footer != null || armed ? (
        <div className={s.paneFooter}>
          {armed ? <div role="status">{t("composer.unsaved")}</div> : null}
          {pane.footer}
        </div>
      ) : null}
    </aside>
  );
}

// SPDX-License-Identifier: LicenseRef-Proprietary
import { useLayoutEffect, useRef, type RefObject } from "react";
import { isImeKey, leaveImeKey } from "../../lib/pure/ime";
import s from "./person-day-grid.module.css";

type Props = {
  open: boolean;
  value: string;
  label: string;
  onChange: (value: string | null) => void;
  onCommit: (then: "down" | "right" | "stay") => void;
  /** The grid's table, and whether the keys were in the input that has just left. */
  tableRef: RefObject<HTMLTableElement | null>;
  heldRef: RefObject<boolean>;
  /** An Enter that ended a composition is still down: some browsers send it a second time once the syllable is in. */
  enterDownRef: RefObject<boolean>;
};

/**
 * The input of one cell. Closed it is unseen and has the grid's keys, so that a composition starts in it and keeps its first
 * syllable; open it is the editor: Enter commits and moves down, Tab right, Esc cancels. A composition is never cut: the
 * input stays the same element as it opens.
 */
export function CellInput({ open, value, label, onChange, onCommit, tableRef, heldRef, enterDownRef }: Props) {
  const input = useRef<HTMLInputElement>(null);
  useLayoutEffect(() => {
    const el = input.current!;
    if (open || heldRef.current || document.activeElement === tableRef.current) el.focus({ preventScroll: true });
    // Typing has left the caret there already, and moving it would end a composition.
    if (open && el.selectionStart !== el.value.length) el.setSelectionRange(el.value.length, el.value.length);
    heldRef.current = false;
    // Read as it leaves, while still in the page.
    return () => { heldRef.current = document.activeElement === el; };
  }, [open, tableRef, heldRef]);
  return (
    <input
      ref={input}
      className={open ? s.editor : s.ready}
      data-page-keys={open ? undefined : ""}
      // Where the style cannot size it to its text.
      size={value.length + 1}
      aria-label={label}
      value={value}
      onChange={(e) => onChange(e.target.value)}
      // A composing Escape or Tab is the input method's; the Tab's own move is cancelled too, so the focus stays here.
      onKeyDownCapture={(e) => (leaveImeKey(e), e.key === "Tab" && isImeKey(e) && e.preventDefault())}
      onKeyDown={(e) => {
        if (!open) return;
        if (isImeKey(e)) return void (e.key === "Enter" && e.nativeEvent.isComposing && (enterDownRef.current = true));
        // The page's save takes along what stands in the open cell.
        if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "s") return onCommit("stay");
        e.stopPropagation();
        if (e.key === "Enter") {
          e.preventDefault();
          if (!enterDownRef.current) onCommit("down");
        } else if (e.key === "Tab") {
          e.preventDefault();
          onCommit("right");
        } else if (e.key === "Escape") onChange(null);
      }}
      onCompositionEnd={() => enterDownRef.current && onCommit("down")}
      onBlur={() => open && onCommit("stay")}
    />
  );
}

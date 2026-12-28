// SPDX-License-Identifier: LicenseRef-Proprietary
import { useLayoutEffect, useRef } from "react";
import k from "./input.module.css";

/** Puts the list where all of it can be read: under its cell, above it where the view ends there, and between the pinned columns and the view's far side. */
function place(list: HTMLElement) {
  const cell = list.parentElement!, at = cell.getBoundingClientRect(), page = document.documentElement;
  let view = cell.closest('[role="grid"]')!.parentElement;
  while (view && getComputedStyle(view).overflowY === "visible") view = view.parentElement;
  const box = view?.getBoundingClientRect();
  const pinned = [...cell.parentElement!.children].findLast((other) => getComputedStyle(other).position === "sticky");
  const left = Math.max(box ? box.left + view!.clientLeft : 0, pinned?.getBoundingClientRect().right ?? 0);
  const right = Math.min(page.clientWidth, box ? box.left + view!.clientLeft + view!.clientWidth : Infinity);
  const bottom = Math.min(page.clientHeight, box ? box.top + view!.clientTop + view!.clientHeight : Infinity);
  list.style.maxWidth = `${right - left}px`;
  list.style.left = `${Math.max(left - at.left, Math.min(0, right - at.left - list.offsetWidth))}px`;
  list.toggleAttribute("data-up", at.bottom + list.offsetHeight > bottom);
}

/**
 * A choice cell's options, on a line of their own by its cell, no wider than its text: a press beside it is for the cell
 * there. The one Enter saves is selected and bold; until there is one, the first shows unchosen. A press picks the option
 * shown, and the input keeps focus, so its text is not saved on the way.
 */
export function ChoiceList({ id, label, options, on, onPick }: {
  id: string; label: string; options: readonly string[]; on: number | null; onPick: (option: string) => void;
}) {
  const list = useRef<HTMLSpanElement>(null);
  // After the grid has scrolled its cell into view, which it does in the same commit.
  useLayoutEffect(() => queueMicrotask(() => list.current && place(list.current)));
  return (
    <span ref={list} id={id} role="listbox" aria-label={label} className={`popover ${k.options}`}>
      {options.map((o, i) => (
        // oxlint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/interactive-supports-focus -- The combobox input keeps focus and picks with the arrows and Enter; the click is the pointer's way.
        <span key={o} id={`${id}-${i}`} role="option" aria-selected={i === on} className={i === (on ?? 0) ? undefined : "sr-only"}
          onMouseDown={(e) => e.preventDefault()} onClick={() => onPick(o)}>{i === on ? <b>{o}</b> : o}</span>
      ))}
      {options.length > 1 && on !== null && <span className="muted num" aria-hidden> {on + 1}/{options.length}</span>}
    </span>
  );
}

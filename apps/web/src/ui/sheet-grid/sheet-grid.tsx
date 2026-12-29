// SPDX-License-Identifier: LicenseRef-Proprietary
import { Fragment, useEffectEvent, useImperativeHandle, useLayoutEffect, useReducer, useRef, useState, type ClipboardEvent, type KeyboardEvent, type MouseEvent, type ReactNode, type Ref } from "react";
import { flushSync } from "react-dom";
import { AlertTriangle } from "lucide-react";
import { t } from "@console/i18n";
import { isRightPress } from "../../lib/mod-hint";
import { matches } from "../../lib/pure/keys";
import { TextInput } from "../field/field";
import { ChoiceList } from "./choice-list";
import { heldOption, highlighted, narrow } from "./choices";
import { readClipboard, writeClipboard } from "./clipboard";
import type { Box } from "./place";
import { at as rangeAt, indexOf, inRect, moveRange, rectIn, type Cell } from "./range";
import { useActiveCell, type At } from "./use-active-cell";
import { gridPageStep, useGridWindow, useKeptFocus, usePasteOn } from "./use-grid-window";
import s from "./sheet-grid.module.css";
import k from "./input.module.css";
import m from "./window.module.css";

const DEFAULT_VISIBLE = 25, DEFAULT_OVERSCAN = 10;

type SheetGridCell = {
  label: string;
  value: string;
  previous?: ReactNode;
  changed?: boolean;
  // keepOnPaste: a pasted block of more than one cell leaves the cell as it is; typing still changes it.
  invalid?: boolean; readOnly?: boolean; keepOnPaste?: boolean;
  error?: ReactNode;
  suggestion?: { value: string; content: ReactNode };
};
export type SheetGridColumn<R> = {
  key: string;
  header: ReactNode;
  meta?: ReactNode;
  metaTone?: "warn" | "info";
  options?: readonly string[] | ((row: R) => readonly string[]);
  /** Only an option is a value here: Enter takes the first option typing narrows to, where another column saves the text. */
  listed?: boolean;
  /** Editing starts from an empty cell, never from what the cell shows (a masked value is retyped, not edited). */
  blankEdit?: boolean;
  cell: (row: R, rowIndex: number) => SheetGridCell;
};
type SheetGridLeadingColumn<R> = { key: string; header: ReactNode; cell: (row: R) => ReactNode; className?: string };
type SheetGridTailColumn<R> = { header: ReactNode; cell: (row: R) => { tone: "changed" | "error" | "same"; content: ReactNode } };

/** A grid holds rows and nothing else, so what is said in it is a row of one cell. */
const Tip = ({ children }: { children: ReactNode }) => <div role="row" className={s.tip} data-tip><div role="gridcell"><div role="status">{children}</div></div></div>;
const same = (a: At | null, r: number, c: number) => a?.r === r && a.c === c;
const choiceWords = <R,>(f: SheetGridColumn<R>, row: R) => (typeof f.options === "function" ? f.options(row) : f.options) ?? [];
const pickable = <R,>(f: SheetGridColumn<R>, row: R, text: string) => narrow(choiceWords(f, row), text);
/** `focus` gives the keys to the active cell, and to the grid itself where none is chosen. */
export type SheetGridHandle = { fillDown: () => void; focus: () => void };

/**
 * An editable, windowed data grid. It owns keyboard focus, rectangular selection and IME-safe editing; callers own
 * values, validation, labels and the eventual command. The focused cell keeps an input mounted even outside edit mode
 * so a printable key or an IME composition cannot lose its first character.
 */
export function SheetGrid<R>({
  rows: listed, rowKey, columns: offered, leading, tail, rowHeader, label, onCell, parsePaste, onPaste, activeCell, onActiveChange,
  visibleRows = DEFAULT_VISIBLE, overscan = DEFAULT_OVERSCAN, handleRef, idPrefix = "grid",
}: {
  rows: readonly R[];
  rowKey: (row: R) => string;
  columns: readonly SheetGridColumn<R>[];
  leading: readonly SheetGridLeadingColumn<R>[];
  tail: SheetGridTailColumn<R>;
  rowHeader: ReactNode;
  label: string;
  /** `column`: its key. A row is given as it was when its cell was opened. */
  onCell: (row: R, column: string, text: string) => void;
  parsePaste: (text: string) => readonly (readonly string[])[];
  /** Takes a pasted block and the selected cells, if any. The caller says whose rows it is about: the grid never writes a block by row order itself. `false`: it takes a cell to say, and none is chosen. */
  onPaste: (block: readonly (readonly string[])[], box: Box | null) => false | void;
  /** The cell the caller asks for, by its row's and its column's key; another one than before takes the focus. */
  activeCell?: Cell | null;
  onActiveChange?: (cell: Cell) => void;
  visibleRows?: number;
  overscan?: number;
  handleRef?: Ref<SheetGridHandle>;
  /** Cell ids start with it: a second grid on the page needs its own. */
  idPrefix?: string;
}) {
  const id = (r: number, c: number) => `${idPrefix}-${r}-${c}`;
  const { rows, columns, axes, cell: activeKey, asked, waits, active, place, setActive, selection, select, editing, setEditing } = useActiveCell({ listed, offered, rowKey, activeCell, onActiveChange });
  const [typed, setTyped] = useState("");
  // The option picked with the arrows or held by the cell opened; none until then.
  const [opt, setOpt] = useState<number | null>(null);
  // Letters or a paste came while no cell was chosen: said until one is.
  const [unchosen, setUnchosen] = useState(false);
  if (unchosen && active) setUnchosen(false);
  // Counts the times the person or the caller asked for the active cell to be in view with the keys in it.
  const [wanted, want] = useReducer((n: number) => n + 1, 0);
  const input = useRef<HTMLInputElement>(null), gridRef = useRef<HTMLDivElement>(null), keepFocus = useKeptFocus(gridRef, input);
  // A blur during a move runs before re-render; handlers must read the edited cell synchronously.
  const editingNow = useRef<typeof editing>(null);
  const enterAfterIme = useRef(false);
  const startEditing = (r: number, c: number) => setEditing((editingNow.current = { row: rows[r]!, col: columns[c]!.key, rows, columns }));
  const shown = (row: R, r: number, c: number) => columns[c]!.cell(row, r).value;
  const rect = rectIn(selection, axes);
  const move = (r: number, c: number) => {
    if (!rows.length || !columns.length) return;
    setActive({ r: Math.max(0, Math.min(rows.length - 1, r)), c: Math.max(0, Math.min(columns.length - 1, c)) });
    want();
  };
  const nextError = (r: number, c: number) => {
    const flat = rows.flatMap((row, ri) => columns.map((column, ci) => ({ ri, ci, bad: column.cell(row, ri).invalid })));
    const next = flat.find((cell) => cell.bad && (cell.ri > r || (cell.ri === r && cell.ci > c))) ?? flat.find((cell) => cell.bad);
    if (next) move(next.ri, next.ci);
  };
  const fillDown = () => {
    const box = rectIn(selection, axes);
    if (!box) return;
    for (let c = box.left; c <= box.right; c++) for (let r = box.top + 1; r <= box.bottom; r++)
      if (!columns[c]!.cell(rows[r]!, r).readOnly) onCell(rows[r]!, columns[c]!.key, shown(rows[box.top]!, box.top, c));
  };
  useImperativeHandle(handleRef, () => ({ fillDown: () => (fillDown(), keepFocus.take()), focus: () => (keepFocus.take(), want()) }));
  const clear = (r: number, c: number) => {
    const box = rectIn(selection, axes) ?? { top: r, bottom: r, left: c, right: c };
    want();
    for (let ri = box.top; ri <= box.bottom; ri++) for (let ci = box.left; ci <= box.right; ci++) if (!columns[ci]!.cell(rows[ri]!, ri).readOnly) onCell(rows[ri]!, columns[ci]!.key, "");
  };
  // retyping: a masked cell opened to be retyped keeps its value when left empty; Backspace or Delete is what clears it.
  // touched: something was typed, picked or cleared since the cell was opened. A cell only looked at says nothing when left.
  const retyping = useRef(false), touched = useRef(false);
  const begin = (r: number, c: number, text: string, retype?: boolean) => {
    retyping.current = Boolean(retype);
    const el = input.current;
    if (el) {
      el.value = text;
      el.setSelectionRange(text.length, text.length);
    }
    setTyped(text);
    // Opened empty on a cell that holds an option, that option is the pick: Enter keeps it, and the arrows move on from it.
    setOpt(text ? null : heldOption(choiceWords(columns[c]!, rows[r]!), shown(rows[r]!, r, c)));
    startEditing(r, c);
    want();
  };
  const leave = (commit: boolean, to?: At, choice?: string) => {
    const el = input.current;
    const was = editingNow.current;
    editingNow.current = null;
    enterAfterIme.current = false;
    if (was && el) {
      const column = columns.find(({ key }) => key === was.col)!, options = pickable(column, was.row, el.value), at = highlighted(options, el.value, opt, column.listed);
      const value = choice ?? (at === null ? el.value : options[at]!);
      // Enter and Tab (`to`) also take the option the list shows for the text the cell was opened with.
      if (commit && (touched.current || choice !== undefined || (to && opt === null && value !== el.value)) && !(retyping.current && value === "")) onCell(was.row, was.col, value);
      el.value = "";
    }
    retyping.current = touched.current = false;
    setEditing(null);
    setTyped("");
    setOpt(null);
    if (to) move(to.r, to.c);
  };
  const { first, last, rowHeight, reveal } = useGridWindow(gridRef, rows.length, visibleRows, overscan, active?.r ?? null);
  const show = useEffectEvent(() => {
    if (!input.current) return;
    reveal();
    input.current.parentElement!.scrollIntoView({ block: "nearest", inline: "nearest", behavior: "instant" });
    keepFocus.take();
  });
  const measured = rowHeight > 1;
  // When a person or the caller asks for a cell, and once the rows have their height. A list that changes asks for none: the focus and the view stay where the person works.
  useLayoutEffect(() => show(), [activeKey?.row, activeKey?.col, wanted, measured]);
  const save = useEffectEvent(() => waits && flushSync(() => leave(true)));
  useLayoutEffect(() => queueMicrotask(save), [asked?.row, asked?.col]);

  const nav = (e: KeyboardEvent<HTMLElement>, r: number, c: number) => {
    if (!rows[r] || !columns[c]) return;
    const selected = selection && indexOf(selection.focus, axes);
    const current = selected?.r === r && selected.c === c ? selection! : rangeAt(rowKey(rows[r]!), columns[c]!.key);
    const page = e.key === "PageUp" || e.key === "PageDown" ? gridPageStep(gridRef.current!, visibleRows) : 1;
    const moved = moveRange(current, e.key, e.shiftKey, axes, page, e.ctrlKey || e.metaKey);
    if (moved) {
      e.preventDefault();
      select(moved);
      const focus = indexOf(moved.focus, axes)!;
      return move(focus.r, focus.c);
    }
    if (e.key === "F8") return (e.preventDefault(), nextError(r, c));
    if (matches(e, "Mod+d")) return (e.preventDefault(), want(), fillDown());
    const cell = columns[c]!.cell(rows[r]!, r);
    if (!cell.readOnly && e.key === "Enter" && cell.suggestion) return (e.preventDefault(), want(), onCell(rows[r]!, columns[c]!.key, cell.suggestion.value));
    // A choice or a masked cell opens empty, and left empty keeps what it holds.
    const fresh = Boolean(choiceWords(columns[c]!, rows[r]!).length || columns[c]!.blankEdit);
    if (!cell.readOnly && (e.key === "F2" || e.key === "Enter")) return (e.preventDefault(), begin(r, c, fresh ? "" : cell.value, fresh));
    if (e.key === "Backspace") return (e.preventDefault(), cell.readOnly ? undefined : (begin(r, c, ""), (touched.current = true)));
    if (e.key === "Delete") return (e.preventDefault(), clear(r, c));
  };
  const edit = (e: KeyboardEvent<HTMLInputElement>, r: number, c: number) => {
    // A key that ends an IME composition belongs to the composition; an Enter there applies once it has ended.
    if (e.nativeEvent.isComposing || e.keyCode === 229) return void (e.key === "Enter" && (enterAfterIme.current = true));
    const options = pickable(columns[c]!, rows[r]!, e.currentTarget.value);
    if (options.length && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      e.preventDefault();
      touched.current = true;
      const at = highlighted(options, e.currentTarget.value, opt, columns[c]!.listed), down = e.key === "ArrowDown";
      return setOpt(at === null ? (down ? 0 : options.length - 1) : (at + (down ? 1 : options.length - 1)) % options.length);
    }
    if (e.key === "Enter" || e.key === "Tab") return (e.preventDefault(), leave(true, { r: e.key === "Enter" ? r + 1 : r, c: e.key === "Tab" ? c + 1 : c }));
    if (e.key === "Escape") return (e.preventDefault(), want(), leave(false));
  };
  usePasteOn(gridRef, input, (e) => {
    const block = editing || !e.clipboardData ? [] : readClipboard(e.clipboardData, parsePaste);
    if (!block.length) return;
    e.preventDefault();
    want();
    if (onPaste(block, rect) === false) setUnchosen(true);
  });
  const copy = (e: ClipboardEvent) => {
    if (editing) return;
    const box = rectIn(selection, axes) ?? (active ? { top: active.r, bottom: active.r, left: active.c, right: active.c } : null);
    if (!box) return;
    e.preventDefault();
    writeClipboard(e.clipboardData, Array.from({ length: box.bottom - box.top + 1 }, (row, dr) =>
      Array.from({ length: box.right - box.left + 1 }, (column, dc) => shown(rows[box.top + dr]!, box.top + dr, box.left + dc))));
  };
  const onGridKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (active) return;
    // In no cell, a key that moves chooses the one now in that place, and F8 the first error from there on.
    const moves = moveRange(null, e.key, false, axes);
    if (e.key === "F8" || moves) e.preventDefault();
    if (e.key === "F8") nextError(place.r, place.c - 1);
    else if (moves) move(place.r, place.c);
    else if (e.key.length === 1 && !e.ctrlKey && !e.metaKey) setUnchosen(true);
  };

  const editableStart = leading.length + 2;
  const colCount = leading.length + columns.length + 2;
  /** A press anywhere in somebody's row chooses the cell under it, and on what takes no value (a number, a name, a status) their cell in the active column. */
  const press = (e: MouseEvent, r: number) => {
    const at = Number((e.target as Element).closest("[aria-colindex]")?.ariaColIndex) - editableStart, c = columns[at] ? at : Math.min(place.c, columns.length - 1);
    // The second press of two is for the cell of the first: a row that left between them has brought another one there.
    if (e.detail > 1 && !same(active, r, c)) return e.preventDefault();
    if (c < 0 || (same(active, r, c) && editing)) return;
    // The range stays chosen under the right button: the keys still copy it and paste into it.
    if (isRightPress(e) && inRect(rect, r, c)) return (e.preventDefault(), keepFocus.take());
    // Before the press moves the input: the blur that follows would read the new cell's.
    if (editingNow.current) leave(true);
    const next = rangeAt(rowKey(rows[r]!), columns[c]!.key);
    select(e.shiftKey && selection ? { anchor: selection.anchor, focus: next.focus } : next);
    if (!same(active, r, c)) setActive({ r, c });
  };

  /** Two presses open the cell of the first one, wherever the second fell; in an open cell they are the text's. */
  const open = () => {
    const column = active && columns[active.c]!, cell = active && column!.cell(rows[active.r]!, active.r);
    if (column && cell && !editing && !cell.readOnly) begin(active.r, active.c, column.blankEdit ? "" : cell.value, column.blankEdit);
  };

  // The active row is drawn wherever the list is scrolled: its input has the keys for as long as a cell is chosen.
  const drawn = Array.from({ length: last - first }, (_, i) => first + i);
  if (active && active.r < first) drawn.unshift(active.r);
  if (active && active.r >= last) drawn.push(active.r);
  const gap = (after: number, before: number) => before - after > 1 && <svg height={(before - after - 1) * rowHeight} className={m.spacer} aria-hidden />;
  const activeView = active && columns[active.c]!.cell(rows[active.r]!, active.r);
  return (
    <div ref={(element) => {
      gridRef.current = element;
      element?.style.setProperty("--sheet-cols", String(columns.length));
      element?.style.setProperty("--sheet-rows", String(rows.length + 1));
      if (leading.length) element?.style.setProperty("--sheet-lead", `repeat(${leading.length}, calc(var(--space-6) * 2.5))`);
      else element?.style.removeProperty("--sheet-lead");
    }} className={`${s.grid} ${m.grid}`} role="grid" tabIndex={active ? -1 : 0} onKeyDown={onGridKeyDown} onCopy={copy}
      onFocus={(e) => {
        const had = keepFocus.onFocus();
        if (e.target !== e.currentTarget) return;
        if (active) keepFocus.take();
        else if (!had) move(place.r, place.c);
      }}
      onMouseDown={keepFocus.onMouseDown} onBlur={keepFocus.onBlur}
      aria-label={label} aria-rowcount={rows.length + 1} aria-colcount={colCount} aria-multiselectable>
      <div role="row" aria-rowindex={1} className={s.head}>
        <span role="columnheader" aria-colindex={1} className={`${s.n} ${s.stickyRow}`}>{rowHeader}</span>
        {leading.map((column, c) => <span key={column.key} role="columnheader" aria-colindex={c + 2} className={c === 0 ? s.stickyLead : undefined}>{column.header}</span>)}
        {columns.map((column, c) => <span key={column.key} role="columnheader" aria-colindex={editableStart + c} className={s.colHead}>{column.header}{column.meta && <span className={s.tag} data-tone={column.metaTone}>{column.meta}</span>}</span>)}
        <span role="columnheader" aria-colindex={colCount}>{tail.header}</span>
      </div>
      {drawn.map((r, i) => {
        const row = rows[r]!, st = tail.cell(row);
        return (
          <Fragment key={rowKey(row)}>
          {gap(drawn[i - 1] ?? -1, r)}
          <div role="row" aria-rowindex={r + 2} className={`${s.row} ${m.row}`} onMouseDown={(e) => press(e, r)}>
            <span role="rowheader" aria-colindex={1} className={`${s.n} ${s.stickyRow}`}>{r + 1}</span>
            {leading.map((column, c) => <span key={column.key} role="gridcell" aria-colindex={c + 2} className={`${column.className ?? ""} ${c === 0 ? s.stickyLead : ""}`}>{column.cell(row)}</span>)}
            {columns.map((f, c) => {
              const cell = f.cell(row, r);
              const changed = cell.changed;
              const bad = cell.invalid;
              const cellName = cell.label;
              const isEditing = editing?.col === f.key && rowKey(editing.row) === rowKey(row);
              const options = isEditing ? pickable(f, row, typed) : [];
              const on = highlighted(options, typed, opt, f.listed);
              const listId = `${id(r, c)}-options`;
              return (
                <span
                  key={f.key} id={id(r, c)} role="gridcell" aria-colindex={editableStart + c} aria-selected={inRect(rect, r, c)} tabIndex={-1}
                  // oxlint-disable-next-line jsx-a11y/role-supports-aria-props -- WAI-ARIA 1.2 supports aria-readonly on gridcell; the bundled role metadata omits it.
                  aria-label={cellName} aria-readonly={cell.readOnly || undefined} aria-invalid={bad || undefined} className={`${s.cell} ${k.cell}`}
                  data-changed={changed || undefined} data-bad={bad || undefined} data-editing={isEditing || undefined} data-readonly={cell.readOnly || undefined}
                  onFocus={(e) => e.target === e.currentTarget && (same(active, r, c) ? keepFocus.take() : setActive({ r, c }))}
                  onDoubleClick={open}
                >
                  {!isEditing && changed && <s className={s.old}>{cell.previous}</s>}
                  {!isEditing && <span className={changed ? s.new : undefined}>{cell.value}</span>}
                  {same(active, r, c) && (
                    <TextInput
                      ref={input} aria-label={cellName} className={isEditing ? k.edit : k.catch} autoComplete="off" readOnly={cell.readOnly}
                      role={choiceWords(f, row).length ? "combobox" : undefined} aria-expanded={choiceWords(f, row).length ? isEditing : undefined}
                      aria-controls={options.length ? listId : undefined} aria-activedescendant={on === null ? undefined : `${listId}-${on}`}
                      onInput={(e) => !cell.readOnly && (want(), (touched.current = true), setTyped(e.currentTarget.value), setOpt(null), editingNow.current || startEditing(r, c))}
                      onCompositionStart={() => !cell.readOnly && (editingNow.current || startEditing(r, c))}
                      onCompositionEnd={() => enterAfterIme.current && leave(true, { r: r + 1, c })}
                      onKeyDown={(e) => (editingNow.current ? edit(e, r, c) : nav(e, r, c))}
                      // Another window takes the keys and leaves the cell open, as a spreadsheet does.
                      onBlur={(e) => editingNow.current && document.activeElement !== e.target && leave(true)}
                    />
                  )}
                  {options.length > 0 && <ChoiceList id={listId} label={cellName} options={options} on={on} onPick={(o) => leave(true, undefined, o)} />}
                </span>
              );
            })}
            <span role="gridcell" aria-colindex={colCount} className={s.status} data-tone={st.tone}>{st.tone === "error" && <AlertTriangle size={12} aria-hidden />}{st.content}</span>
          </div>
          </Fragment>
        );
      })}
      {gap(drawn.at(-1) ?? -1, rows.length)}
      {unchosen && <Tip>{t("bulkGrid.unchosen")}</Tip>}
      {activeView?.invalid && activeView.error && (
        <Tip>
          <AlertTriangle size={14} aria-hidden />
          <b>{activeView.error}</b>
          {activeView.suggestion && <span>{activeView.suggestion.content}</span>}
        </Tip>
      )}
    </div>
  );
}

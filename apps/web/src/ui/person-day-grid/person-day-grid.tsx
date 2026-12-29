import { Fragment, useEffect, useId, useImperativeHandle, useLayoutEffect, useRef, useState, type FocusEvent, type KeyboardEvent, type ReactNode, type Ref } from "react";
import { isImeKey } from "../../lib/pure/ime";
import { at, indexOf, inRect, moveRange, rectIn, spanIn, type Cell, type Range } from "../sheet-grid/range";
import { CellInput } from "./cell-input";
import s from "./person-day-grid.module.css";

export type { Cell, Range };
export type DayColumn = { key: string; label: ReactNode; sub: ReactNode; tone?: "holiday" | "rest" };
type SideColumn<R> = { key: string; header: ReactNode; cell: (r: R) => ReactNode; width: "code" | "name" | "text" | "total"; hideOnPhone?: boolean };
type CellLook = "draft" | "refused" | "saved" | "locked" | undefined;
export type GridFooterRow = {
  key: string;
  /** Text, since a label cut short within the lead columns shows it in full as its title. */
  label: string;
  day: (dayIndex: number) => ReactNode;
  tail: readonly ReactNode[];
};
type CellBadgeTone = "dot" | "plan" | "annual" | "half" | "holiday" | "overtime" | "unapproved" | "late" | "absent" | "blocking";

/** Compact 1-2 character badge or dot inside a Console month grid cell. */
export function GridCellBadge({ tone, children }: {
  /** Semantic visual tone for the cell badge. */
  tone: CellBadgeTone;
  /** Short 1-2 character badge text or glyph. */
  children: ReactNode;
}) {
  return <bdi className={tone === "dot" ? s.cellDot : s.cellBadge} data-badge={tone}>{children}</bdi>;
}

/** A marked corner, as a spreadsheet marks a cell with a note: something about the day waits beside what the cell shows. */
export const GridCellCorner = () => <span className={s.cellCorner} data-corner />;

type Props<R> = {
  label: string;
  /** Rows matching the scope on the server (aria-rowcount), loaded or not. */
  total: number;
  rows: readonly R[];
  rowKey: (r: R) => string;
  lead: readonly SideColumn<R>[];
  days: readonly DayColumn[];
  /** Some day of the period holds more than four characters: every day column is drawn wider, whether that day is drawn or not. */
  wideDays?: boolean;
  tail: readonly SideColumn<R>[];
  /** Optional group header above the tail columns, at the end of the first head row; the tail headers move to a second row (2-row thead). */
  tailGroupHeader?: ReactNode;
  /** Active/selected employee row key highlighted with the selected row bar. */
  activeRowId?: string;
  /** Optional summary rows rendered inside tfoot beneath the grid body. */
  footerRows?: readonly GridFooterRow[];
  cell: (r: R, day: number) => ReactNode;
  look: (r: R, day: number) => CellLook;
  /** The cell's own background where people differ on a day; without it, its column's. */
  tone?: (r: R, day: number) => DayColumn["tone"];
  /** The cell's text for screen readers (value, marks, draft state). */
  describe: (r: R, day: number) => string;
  /** By row and column key; null (or a corner not shown) selects nothing. */
  range: Range | null;
  /** The new selection. Never a commit: the grid commits the open editor itself before a person moves the selection, and
   * its own collapse (the people under a range changed) leaves the editor and what is being typed alone. */
  onRange: (range: Range) => void;
  /** The open editor and the cell it belongs to: it is drawn only there, whatever has moved since. */
  editing?: { value: string; cell: Cell } | null;
  /** Absent, the grid is only read. Closed: a typed character opens the editor on it, "" (Enter, F2, a double-click) on what the cell holds. Open: its new text; null cancels. */
  onEdit?: (value: string | null) => void;
  /** Commit the open editor; the grid then moves `then`. */
  onCommit?: (then: "down" | "right" | "stay") => void;
  /** The feature's keys first (⌘D, ⌘↵, =, Delete, P …); true when handled. `own` is false on a link or a button in a cell. */
  onKey?: (e: KeyboardEvent, own: boolean) => boolean;
  /** What has the grid's own keys while no editor is open, for a caller that gives it the focus or must tell it from a control in a cell. */
  keysRef?: Ref<HTMLElement>;
  /** A row group's head is drawn above the first row of each group. */
  groupOf?: (r: R) => string;
};

const OVERSCAN = 8;
/** Whether the active cell keeps an input ready. Not under a finger, where each press would bring the keyboard up. */
const inputReady = () => typeof window !== "undefined" && !window.matchMedia("(pointer: coarse)").matches;
// The table is the grid: focus, the active descendant and the keys live on it (spread, like ui/table).


/**
 * The person × day grid (spec A3, §12.2): sticky header, sticky employee columns on the left and totals on the right,
 * virtual rows, range selection (Shift+arrows, drag, a name selects the row, a day header the column), type-to-edit
 * with an input that commits on Enter or Tab only outside an IME composition. It owns no data: the feature passes what
 * each cell draws (`cell`), how it looks (`look`) and the keys it handles first (`onKey`). Focus ≠ selection: the
 * focused cell carries the outline, the range the selected fill. `role="grid"` with aria-rowcount and aria-rowindex.
 */
export function PersonDayGrid<R>(p: Props<R>) {
  const id = useId();
  const box = useRef<HTMLDivElement>(null);
  const [scroll, setScroll] = useState({ top: 0, height: 600 });
  // Virtual rows are placed by the height the CSS gives a row. It is read where the rows are, since a container or a
  // visual style may set the token, and again on resize; 32 is the base value, kept where nothing can be read.
  // The box's height is read with it: before the first scroll nothing else reports it, and a box taller than the
  // 600 assumed above would draw too few rows.
  const [rowHeight, setRowHeight] = useState(32);
  useLayoutEffect(() => {
    const read = () => {
      const height = parseFloat(getComputedStyle(box.current!).getPropertyValue("--row-h-compact"));
      if (height > 0) setRowHeight(height);
      const boxHeight = box.current!.clientHeight;
      if (boxHeight > 0) setScroll((was) => was.height === boxHeight ? was : { ...was, height: boxHeight });
    };
    read();
    window.addEventListener("resize", read);
    return () => window.removeEventListener("resize", read);
  }, []);
  const [drag, setDrag] = useState(false);
  // Where the pointer last was. A drag extends only when the pointer itself moves: content moving under a still pointer
  // (a line over the grid going as a press collapses the selection) also enters the next cell, at the same point.
  const pointer = useRef({ x: NaN, y: NaN });
  const at0 = (e: { clientX: number; clientY: number }) => (pointer.current = { x: e.clientX, y: e.clientY });
  const table = useRef<HTMLTableElement>(null);
  const [ready] = useState(inputReady);
  // Tab from outside comes to the table, which hands the focus on to its input; from inside, Shift+Tab passes it by.
  const [inside, setInside] = useState(false);
  // The keys stay with the grid when the input that had them leaves its cell: the next cell's takes them, else the table.
  // A press moves the focus by itself.
  const held = useRef(false), pressed = useRef(false), enterDown = useRef(false);
  // Somebody is here by pointer. Safari gives the focus to the table even for a press on a button in a row, and the sheet
  // that button opened gives it back to the table.
  const byPress = useRef(false);
  useLayoutEffect(() => {
    if (held.current && !pressed.current) table.current?.focus({ preventScroll: true });
    held.current = pressed.current = false;
  });
  const keys = () => (!p.editing && table.current?.querySelector<HTMLElement>(`.${s.ready}`)) || table.current;
  useImperativeHandle(p.keysRef, () => keys()!);
  const axes = { rows: p.rows.map(p.rowKey), cols: p.days.map((d) => d.key) };
  const rect = rectIn(p.range, axes);
  const f = p.range && indexOf(p.range.focus, axes);
  // A selection over several rows is the people between its corners; a re-sort or an insert between them changes who
  // that is, so it collapses to its focus rather than silently cover someone else (a one-row range never changes).
  const span = spanIn(p.range, axes);
  const seen = useRef({ range: p.range, span });
  useLayoutEffect(() => {
    if (p.range && seen.current.range === p.range && seen.current.span !== span && p.range.anchor.row !== p.range.focus.row) p.onRange({ anchor: p.range.focus, focus: p.range.focus });
    seen.current = { range: p.range, span };
  });
  const first = Math.max(0, Math.floor(scroll.top / rowHeight) - OVERSCAN);
  const last = Math.min(p.rows.length, Math.ceil((scroll.top + scroll.height) / rowHeight) + OVERSCAN);
  const cellId = (r: number, c: number) => `${id}-r${r}-c${c}`;
  const focusRow = f?.r;

  // Every new range is followed, not only a new column: the box may have been scrolled away by hand since.
  // A press never scrolls: the box would move under the pointer, and the second press of a double press would land on
  // the next person. What is still cut off then comes into view with the editor, or with the next key.
  const focusCol = f?.c, editing = !!p.editing, moving = useRef(false), leads = p.lead.length, tails = p.tail.length;
  useEffect(() => {
    const el = box.current;
    if (!el || focusRow === undefined || moving.current) return;
    // The sticky head covers the top of the box, so a row is in view between the head's foot and the box's foot.
    const top = focusRow * rowHeight, bottom = top + el.querySelector("thead")!.offsetHeight + rowHeight;
    if (top < el.scrollTop) el.scrollTop = top;
    else if (bottom > el.scrollTop + el.clientHeight) el.scrollTop = bottom - el.clientHeight;
    // The editor opening is not read above; it brings in the row a press left cut off.
    // oxlint-disable-next-line react/exhaustive-effect-dependencies
  }, [focusRow, rowHeight, editing]);
  useEffect(() => {
    const el = box.current;
    // Any drawn body row has one cell per column (a head row may span the totals); the focused one may not be drawn yet,
    // and none is while the rows have shrunk to at least OVERSCAN fewer than the box was scrolled past, until it reports its scroll.
    const drawn = el?.querySelector("tbody tr:not([aria-hidden])");
    if (!el || !drawn || focusCol === undefined || moving.current) return void (moving.current = false);
    const cells = [...drawn.children].map((c) => ({ c, b: c.getBoundingClientRect() }));
    const frame = el.getBoundingClientRect(), day = cells[leads + focusCol]!.b;
    // A lead that scrolls with the days, or is not drawn at this width, covers nothing.
    const sticky = cells.slice(0, leads).filter(({ c, b }) => b.width && getComputedStyle(c).position === "sticky");
    const from = Math.max(frame.left, ...sticky.map(({ b }) => b.right));
    const right = Math.max(day.right, el.querySelector(`.${s.editor}`)?.getBoundingClientRect().right ?? 0);
    const until = Math.min(frame.left + el.clientWidth, tails ? cells.at(-1)!.b.left : Infinity);
    // Whole pixels: columns can lie on fractions, and the box drops a fraction of a scroll.
    if (day.left < from) el.scrollLeft -= Math.ceil(from - day.left);
    // Never so far that the column's start goes under the lead columns.
    else if (right > until) el.scrollLeft += Math.min(Math.ceil(right - until), Math.floor(day.left - from));
    // The text of an open editor is not read above: opening brings in the column a press left cut off, and typing its new end.
    // oxlint-disable-next-line react/exhaustive-effect-dependencies
  }, [p.range, focusCol, p.editing?.value, leads, tails]);
  useEffect(() => {
    const up = () => (setDrag(false), moving.current = false);
    window.addEventListener("pointerup", up);
    return () => window.removeEventListener("pointerup", up);
  }, []);

  // A press moves the selection: what was being typed is committed first, where it was typed.
  const select = (next: Range) => (moving.current = true, p.editing && (pressed.current = true, p.onCommit?.("stay")), p.onRange(next));
  const keyDown = (e: KeyboardEvent<HTMLTableElement>) => {
    if (isImeKey(e)) return;
    // The open input lets only the page's save through.
    if (p.editing) return void p.onKey?.(e, false);
    if (e.key === "Enter" && enterDown.current) return e.preventDefault();
    // A key on a link or a button in a cell is that control's (Enter follows the link), unless the feature takes it.
    const own = e.target === keys();
    if (p.onKey?.(e, own) || !own) return;
    const moved = moveRange(p.range, e.key, e.shiftKey, axes);
    if (moved) {
      e.preventDefault();
      p.onRange(f ? moved : at(axes.rows[0]!, axes.cols[0]!));
    } else if (!f) {
      return;
    } else if (e.key === "Enter" || e.key === "F2") {
      e.preventDefault();
      p.onEdit?.("");
    } else if (e.key === "Escape") {
      p.onRange({ anchor: p.range!.focus, focus: p.range!.focus });
    } else if (e.target === table.current && e.key.length === 1 && e.key !== "/" && !e.metaKey && !e.ctrlKey && !e.altKey) {
      // Anywhere else the character is typed into the input. No entry begins with "/": it opens the search.
      e.preventDefault();
      p.onEdit?.(e.key);
    }
  };
  const pick = (row: string, col: string, extend: boolean) => select(extend && rect ? { anchor: p.range!.anchor, focus: { row, col } } : at(row, col));
  const firstCol = axes.cols[0]!;
  const lastCol = axes.cols.at(-1)!;
  const headerRows = p.tailGroupHeader ? 2 : 1;
  const footerCount = p.footerRows?.length ?? 0;
  const colCount = p.lead.length + p.days.length + p.tail.length;
  const takesText = ready && !!p.onEdit;
  // The row with the keys is drawn wherever the box is scrolled.
  const keyRow = p.editing ? axes.rows.indexOf(p.editing.cell.row) : takesText ? f?.r ?? -1 : -1;
  const drawn = Array.from({ length: Math.max(0, last - first) }, (_, i) => first + i);
  if (keyRow >= 0 && keyRow < first) drawn.unshift(keyRow);
  if (keyRow >= last) drawn.push(keyRow);
  const gap = (after: number, before: number) => before - after > 1 && <tr aria-hidden><td aria-hidden colSpan={colCount} height={(before - after - 1) * rowHeight} /></tr>;

  return (
    <div ref={box} className={s.box} onScroll={(e) => setScroll({ top: e.currentTarget.scrollTop, height: e.currentTarget.clientHeight })}>
      <table
        ref={table}
        className={s.table}
        data-wide={p.wideDays || undefined}
        {...{
          role: "grid",
          "aria-label": p.label,
          "aria-rowcount": p.total + headerRows + footerCount,
          "aria-colcount": colCount,
          "aria-multiselectable": true,
          "aria-activedescendant": f ? cellId(f.r, f.c) : undefined,
          tabIndex: inside && keyRow >= 0 ? -1 : 0,
          onKeyDown: keyDown,
          onKeyUp: (e: KeyboardEvent) => e.key === "Enter" && (enterDown.current = false),
          onPointerMove: at0,
          onMouseDownCapture: () => { byPress.current = true; },
          onBlur: (e: FocusEvent) => e.currentTarget.contains(e.relatedTarget) || setInside(false),
          // Nothing selected (yet, or its row has left): focus starts on the first cell, by its keys from then on.
          onFocus: (e: FocusEvent) => {
            setInside(true);
            // The focus given back to a table whose selected row has left is no person's coming.
            if (held.current) return;
            if (f) return e.target === table.current && keys() !== e.target && keys()!.focus({ preventScroll: true });
            // Only for the keys: a press chooses by itself or is for the button under it, and going to the first cell would scroll that
            // away. After a press the first arrow takes it.
            if (e.target === e.currentTarget && !byPress.current && p.rows.length && p.days.length) p.onRange(at(axes.rows[0]!, axes.cols[0]!));
          },
        }}
      >
        <thead>
          <tr aria-rowindex={1}>
            {p.lead.map((c) => <th key={c.key} rowSpan={p.tailGroupHeader ? 2 : undefined} className={s.lead} data-w={c.width} data-hide-phone={c.hideOnPhone || undefined}>{c.header}</th>)}
            {p.days.map((d, c) => (
              <th key={d.key} rowSpan={p.tailGroupHeader ? 2 : undefined} className={s.day} data-tone={d.tone} aria-selected={!!rect && c >= rect.left && c <= rect.right} onPointerDown={() => p.rows.length && select({ anchor: { row: axes.rows[0]!, col: d.key }, focus: { row: axes.rows.at(-1)!, col: d.key } })}>
                <span>{d.label}</span>
                <span className={s.sub}>{d.sub}</span>
              </th>
            ))}
            {p.tailGroupHeader ? (
              p.tail.length > 1 ? (
                <>
                  <th colSpan={p.tail.length - 1} className={s.tailGroup}>{p.tailGroupHeader}</th>
                  <th className={s.tailGroupEnd} aria-hidden="true" />
                </>
              ) : (
                <th colSpan={p.tail.length} className={s.tailGroupEnd}>{p.tailGroupHeader}</th>
              )
            ) : (
              p.tail.map((c) => <th key={c.key} className={s.tail} data-w={c.width}>{c.header}</th>)
            )}
          </tr>
          {p.tailGroupHeader && (
            <tr aria-rowindex={2}>
              {p.tail.map((c, ti) => <th key={c.key} className={s.tail} data-w={c.width} data-tail-first={ti === 0 || undefined}>{c.header}</th>)}
            </tr>
          )}
        </thead>
        <tbody>
          {drawn.map((r, i) => {
            const row = p.rows[r]!;
            const key = axes.rows[r]!;
            const group = p.groupOf?.(row);
            const newGroup = group !== undefined && (r === 0 || p.groupOf!(p.rows[r - 1]!) !== group);
            return (
              <Fragment key={key}>
              {gap(drawn[i - 1] ?? -1, r)}
              <tr aria-rowindex={r + headerRows + 1} className={s.row} data-group={newGroup ? group : undefined} data-active={key === p.activeRowId || undefined}>
                {p.lead.map((c, k) => {
                  const value = c.cell(row);
                  return <th key={c.key} className={s.lead} data-w={c.width} data-first={k === 0 || undefined} data-hide-phone={c.hideOnPhone || undefined} title={typeof value === "string" ? value : undefined} onPointerDown={() => select({ anchor: { row: key, col: firstCol }, focus: { row: key, col: lastCol } })}>{value}</th>;
                })}
                {p.days.map((d, c) => {
                  const focused = !!f && r === f.r && c === f.c;
                  const described = p.describe(row, c);
                  // A press in the open editor's cell is the editor's (the caret, a word): selecting would commit and close it.
                  const open = p.editing?.cell.row === key && p.editing.cell.col === d.key;
                  // A press that ends an edit starts no drag: the closing editor moves other cells under the held pointer.
                  return (
                    <td
                      key={d.key}
                      id={cellId(r, c)}
                      {...{ role: "gridcell" }}
                      aria-selected={inRect(rect, r, c)}
                      aria-label={described}
                      title={described}
                      className={s.cell}
                      data-tone={p.tone ? p.tone(row, c) : d.tone}
                      data-look={p.look(row, c)}
                      data-focus={focused || undefined}
                      data-editing={open || undefined}
                      onPointerDown={(e) => (at0(e), open || (p.editing || setDrag(true), pick(key, d.key, e.shiftKey)))}
                      onMouseDown={(e) => open && e.target === e.currentTarget && e.preventDefault()}
                      onPointerEnter={(e) => drag && (e.clientX !== pointer.current.x || e.clientY !== pointer.current.y) && pick(key, d.key, true)}
                      onDoubleClick={() => open || p.onEdit?.("")}
                    >
                      {!open && p.cell(row, c)}
                      {(open || (takesText && focused && !p.editing)) && (
                        <CellInput open={open} value={open ? p.editing!.value : ""} label={described} onChange={(v) => p.onEdit?.(v)} onCommit={(then) => p.onCommit?.(then)} tableRef={table} heldRef={held} enterDownRef={enterDown} />
                      )}
                    </td>
                  );
                })}
                {p.tail.map((c, ti) => <td key={c.key} className={s.tail} data-w={c.width} data-tail-first={ti === 0 || undefined}>{c.cell(row)}</td>)}
              </tr>
              </Fragment>
            );
          })}
          {gap(drawn.at(-1) ?? -1, p.rows.length)}
        </tbody>
        {p.footerRows && p.footerRows.length > 0 && (
          <tfoot>
            {p.footerRows.map((fr, fi) => (
              <tr key={fr.key} aria-rowindex={p.total + headerRows + 1 + fi} className={s.footRow}>
                <th scope="row" colSpan={Math.min(2, p.lead.length)} className={s.footLead} title={fr.label}>{fr.label}</th>
                {p.lead.slice(2).map((c) => (
                  <td key={c.key} className={s.footLeadFiller} data-hide-phone={c.hideOnPhone || undefined} aria-hidden="true" />
                ))}
                {p.days.map((d, c) => (
                  <td key={d.key} className={s.footDay} data-tone={d.tone}>{fr.day(c)}</td>
                ))}
                {p.tail.map((c, ti) => (
                  <td key={c.key} className={s.footTail} data-tail-first={ti === 0 || undefined} data-sticky={ti === p.tail.length - 1 || undefined}>{fr.tail[ti] ?? null}</td>
                ))}
              </tr>
            ))}
          </tfoot>
        )}
      </table>
    </div>
  );
}

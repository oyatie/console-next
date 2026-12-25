// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { at, indexOf, rectIn, rectSize, spanIn, standsAt, type Axes, type Cell, type Range } from "./range";

export type At = { r: number; c: number };
const alike = (a: readonly string[], b: readonly string[]) => a.length === b.length && a.every((key, i) => key === b[i]);
/** The cell being typed in: its row as it was when the cell was opened, its column, and the sheet around it then. */
type Open<R, C> = { row: R; col: string; rows: readonly R[]; columns: readonly C[] };

/**
 * The active cell is a row and a column, never their numbers, and has one owner: the caller where it gives one. A list that
 * changes only changes where the cell is drawn. What is typed in stays drawn, and stays the active cell, until it is left:
 * whatever a filter, a new read or the column picker takes away, and whatever cell the caller asks for meanwhile (`waits`).
 * A cell only stood on goes with its row, and no other takes its place unasked. A range that somebody has left or come into
 * since is not what was chosen, and only its active cell stays.
 */
export function useActiveCell<R, C extends { key: string }>({ listed, offered, rowKey, activeCell, onActiveChange }: {
  listed: readonly R[]; offered: readonly C[]; rowKey: (row: R) => string; activeCell?: Cell | null; onActiveChange?: (cell: Cell) => void;
}) {
  const [own, setOwn] = useState<Cell | null>(null);
  const [editing, setEditing] = useState<Open<R, C> | null>(null);
  /** The active cell as it was drawn last, among its neighbours: they say where it stands once its row or its column has gone. */
  const [last, setLast] = useState<Cell & Axes>({ row: "", col: "", rows: [], cols: [] });
  const asked = activeCell !== undefined ? activeCell : own;
  const cell = editing ? { row: rowKey(editing.row), col: editing.col } : asked;
  const waits = editing !== null && (cell!.row !== asked?.row || cell!.col !== asked.col);

  // Rows and columns of one moment belong together, so a column that is gone brings back the sheet as it was.
  const { rows: now, columns } = editing && !offered.some(({ key }) => key === editing.col) ? editing : { rows: listed, columns: offered };
  const keys = now.map(rowKey), left = editing !== null && !keys.includes(rowKey(editing.row));
  const rows = left ? now.toSpliced(standsAt(rowKey(editing.row), last.rows, keys), 0, editing.row) : now;
  const axes = { rows: left ? rows.map(rowKey) : keys, cols: columns.map(({ key }) => key) };
  const active = cell && indexOf(cell, axes);
  // A row that has left tells nothing new: who comes and goes meanwhile was never beside it.
  if (active && !left && !(cell!.row === last.row && cell!.col === last.col && alike(axes.rows, last.rows) && alike(axes.cols, last.cols))) setLast({ ...cell!, ...axes });
  /** Where the active cell is drawn, or where it stood. */
  const place = active ?? { r: standsAt(last.row, last.rows, axes.rows), c: standsAt(last.col, last.cols, axes.cols) };

  const setActive = ({ r, c }: At) => {
    const next = { row: axes.rows[r]!, col: axes.cols[c]! };
    setOwn(next);
    onActiveChange?.(next);
  };
  const [range, setRange] = useState<(Range & { over: string }) | null>(null);
  const covers = (x: Range) => `${rectSize(rectIn(x, axes)).days}\n${spanIn(x, axes)}`;
  const select = (next: Range) => setRange({ ...next, over: covers(next) });
  const selection = !active || !cell ? null : range?.focus.row === cell.row && range.focus.col === cell.col && range.over === covers(range) ? range : at(cell.row, cell.col);
  return { rows, columns, axes, cell, asked, waits, active, place, setActive, selection, select, editing, setEditing };
}

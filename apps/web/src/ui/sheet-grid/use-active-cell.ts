// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { indexOf, type Cell } from "./range";

export type At = { r: number; c: number };
/** The cell being typed in: its row as it was when the cell was opened, its column, and the sheet around it then. */
type Open<R, C> = { row: R; col: string; rows: readonly R[]; columns: readonly C[] };

/**
 * The active cell is a row and a column, never their numbers, and has one owner: the caller where it gives one. A list that
 * changes only changes where the cell is drawn. What is typed in stays drawn until its cell is left, whatever a filter, a
 * new read or the column picker takes away. A cell only stood on goes with its row, and no other takes its place unasked.
 */
export function useActiveCell<R, C extends { key: string }>({ listed, offered, rowKey, activeCell, onActiveChange }: {
  listed: readonly R[]; offered: readonly C[]; rowKey: (row: R) => string; activeCell?: Cell | null; onActiveChange?: (cell: Cell) => void;
}) {
  const [own, setOwn] = useState<Cell | null>(null);
  const [editing, setEditing] = useState<Open<R, C> | null>(null);
  /** Where the active cell was drawn last. */
  const [place, setPlace] = useState<At>({ r: 0, c: 0 });
  const cell = activeCell !== undefined ? activeCell : own;

  // Rows and columns of one moment belong together, so a column that is gone brings back the sheet as it was.
  const { rows: now, columns } = editing && !offered.some(({ key }) => key === editing.col) ? editing : { rows: listed, columns: offered };
  const keys = now.map(rowKey), left = editing !== null && !keys.includes(rowKey(editing.row));
  const rows = left ? now.toSpliced(place.r, 0, editing.row) : now;
  const axes = { rows: left ? rows.map(rowKey) : keys, cols: columns.map(({ key }) => key) };
  const active = cell && indexOf(cell, axes);
  if (active && (active.r !== place.r || active.c !== place.c)) setPlace(active);

  const setActive = ({ r, c }: At) => {
    const next = { row: axes.rows[r]!, col: axes.cols[c]! };
    setOwn(next);
    onActiveChange?.(next);
  };
  return { rows, columns, axes, cell, active, place, setActive, editing, setEditing };
}

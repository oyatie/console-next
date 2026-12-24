// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState } from "react";
import { indexOf, type Cell } from "./range";

export type At = { r: number; c: number };
/** The cell being typed in: its row as it was when the cell was opened, and its column's key. */
export type Open<R> = { row: R; col: string };

/**
 * The active cell belongs to a row and a column, not to their numbers. When rows come or go it moves with its own row,
 * and a row being typed in stays in the list until its cell is left, whatever a filter or a refetch says. When the row
 * leaves while nothing is typed, the cell stands still, on the row now in its place.
 */
export function useActiveCell<R>({ listed, rowKey, cols, activeCell, onActiveChange }: {
  listed: readonly R[]; rowKey: (row: R) => string; cols: readonly string[]; activeCell?: At | null; onActiveChange?: (at: At | null) => void;
}) {
  const [own, setOwn] = useState<At | null>(null);
  const given = activeCell !== undefined ? activeCell : own;
  const [held, setHeld] = useState<{ given: At | null; at: At | null; cell: Cell | null }>({ given: null, at: null, cell: null });
  const [editing, setEditing] = useState<Open<R> | null>(null);

  const keys = listed.map(rowKey), left = editing !== null && !keys.includes(rowKey(editing.row));
  const rows = left ? listed.toSpliced(held.at?.r ?? 0, 0, editing.row) : listed;
  const axes = { rows: left ? rows.map(rowKey) : keys, cols };
  const cellOf = (at: At | null) => (at && axes.rows[at.r] !== undefined && cols[at.c] !== undefined ? { row: axes.rows[at.r]!, col: cols[at.c]! } : null);

  const found = held.given === given && held.cell ? indexOf(held.cell, axes) : null;
  const active = held.given !== given ? given : !found || (found.r === held.at?.r && found.c === held.at.c) ? held.at : found;
  const cell = found ? held.cell : cellOf(active);
  if (held.given !== given || held.at !== active || held.cell?.row !== cell?.row || held.cell?.col !== cell?.col) setHeld({ given, at: active, cell });

  const setActive = (at: At | null) => {
    // Its row is read now: what is written on the way out of a cell may take a row from the list.
    setHeld({ given: at, at, cell: cellOf(at) });
    setOwn(at);
    onActiveChange?.(at);
  };
  // The caller counts rows as well, so it hears where the cell went.
  useEffect(() => {
    if (active !== given) onActiveChange?.(active);
  }, [active, given, onActiveChange]);
  return { rows, axes, active, setActive, editing, setEditing };
}

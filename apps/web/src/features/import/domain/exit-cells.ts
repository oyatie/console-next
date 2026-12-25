// SPDX-License-Identifier: LicenseRef-Proprietary
// The people whose exit cells the import holds or leaves out, by column. Pure.
import type { ImportRow } from "./contract";

export type ExitCell = NonNullable<ImportRow["exit_cells"]>[number];
export type CellRepairs = Record<string, Record<string, string>>;
const NOT_EXIT = "not_exit";

/** The correction key of a cell; of the last working day given beside the file, the field itself. */
export const repairKey = (c: Pick<ExitCell, "column">) => (c.column ? `exit_date:${c.column}` : "exit_date");
/** Whether the cell's column holds an exit, so that a date typed for the person belongs in the cell. */
export const holdsExit = (c: ExitCell) => c.column !== "" && c.day !== NOT_EXIT;

/** The people with one text that is no date under a column (`text`), or with dates a column holds that are no exit. */
export type ExitGroup = { key: string; sheet: string; label: string; column: string; text: string | null; people: { row: ImportRow; text: string }[] };

/** What is asked first, then what is left out, each by its column. Somebody with an answer of their own is in no text's group. */
export function exitGroups(rows: readonly ImportRow[]): ExitGroup[] {
  const groups = new Map<string, ExitGroup>();
  const add = (row: ImportRow, { column, label, text }: ExitCell, asked: boolean) => {
    const key = JSON.stringify([asked, row.sheet, column, asked && text]);
    const group = groups.get(key) ?? { key, sheet: row.sheet, label, column, text: asked ? text : null, people: [] };
    group.people.push({ row, text });
    groups.set(key, group);
  };
  for (const row of rows) {
    for (const cell of row.exit_cells ?? []) {
      if (row.outcome !== "refused") {
        if (cell.day === NOT_EXIT || cell.answer === NOT_EXIT) add(row, cell, false);
      } else if (holdsExit(cell) && cell.last == null && cell.answer == null) add(row, cell, true);
    }
  }
  const all = [...groups.values()];
  return [...all.filter((g) => g.text !== null), ...all.filter((g) => g.text === null)];
}

/** Everybody of the group still works here: this cell of theirs is no exit. */
export const allWork = (g: ExitGroup): CellRepairs => Object.fromEntries(g.people.map(({ row }) => [row.source_key, { [repairKey(g)]: NOT_EXIT }]));

/** One person still works here: none of their cells is an exit, and a day given beside the file is taken back. */
export const stillWorks = (row: ImportRow): CellRepairs => ({
  [row.source_key]: Object.fromEntries((row.exit_cells ?? []).filter((c) => holdsExit(c) || c.column === "").map((c) => [repairKey(c), c.column ? NOT_EXIT : ""])),
});

/** What a person's changed cells say: a cleared one is no exit, and a cleared day beside the file is taken back. */
export const typedDates = (row: ImportRow, typed: Readonly<Record<string, string>>): CellRepairs => ({
  [row.source_key]: Object.fromEntries(Object.entries(typed).map(([key, text]) => [key, text.trim() || (key === "exit_date" ? "" : NOT_EXIT)])),
});

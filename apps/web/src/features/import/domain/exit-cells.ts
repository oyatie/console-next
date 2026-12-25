// SPDX-License-Identifier: LicenseRef-Proprietary
// The people whose exit cells the import holds or leaves out, by column. Pure.
import type { ImportRow, ReviewItem } from "./contract";
import { repairableCellField } from "./review";

export type ExitCell = NonNullable<ImportRow["exit_cells"]>[number];
export type CellRepairs = Record<string, Record<string, string>>;
const NOT_EXIT = "not_exit";

/** The correction key of a cell; of the last working day given beside the file, the field itself. */
export const repairKey = (c: Pick<ExitCell, "column">) => (c.column ? `exit_date:${c.column}` : "exit_date");
/** Whether the cell's column holds an exit, so that a date typed for the person belongs in the cell. */
export const holdsExit = (c: ExitCell) => c.column !== "" && c.day !== NOT_EXIT;
const unused = (c: ExitCell) => c.day === NOT_EXIT || c.answer === NOT_EXIT;

/** Whether the question is about the person's exit, so its answer shows their exit cells: a date against the stated status too. */
export const asksExit = (item: ReviewItem, row?: ImportRow) =>
  repairableCellField(item) === "exit_date" || (item.reason === "status_conflict" && (row?.exit_cells?.length ?? 0) > 0);

/** The people with one text that is no date under a column (`text`), or with cells of a column that were no exit. */
export type ExitGroup = { key: string; sheet: string; label: string; column: string; text: string | null; people: { row: ImportRow; text: string }[] };

/** What is asked first, then what is left out, each by its column. Somebody with an answer of their own is in no text's group. */
export function exitGroups(rows: readonly ImportRow[]): ExitGroup[] {
  const groups = new Map<string, ExitGroup>();
  const add = (row: ImportRow, cell: ExitCell, asked: boolean) => {
    const { column, label, text } = cell;
    const key = JSON.stringify([asked, row.sheet, column, asked && text]);
    const group = groups.get(key) ?? { key, sheet: row.sheet, label, column, text: asked ? text : null, people: [] };
    group.people.push({ row, text });
    groups.set(key, group);
  };
  for (const row of rows) {
    for (const cell of row.exit_cells ?? []) {
      if (row.outcome !== "refused") {
        if (unused(cell)) add(row, cell, false);
      } else if (holdsExit(cell) && cell.last == null && cell.answer == null) add(row, cell, true);
    }
  }
  const all = [...groups.values()];
  return [...all.filter((g) => g.text !== null), ...all.filter((g) => g.text === null)];
}

/** The text is an exit date for nobody of the group; it says nothing of their other cells. */
export const noExit = (g: ExitGroup): CellRepairs => Object.fromEntries(g.people.map(({ row }) => [row.source_key, { [repairKey(g)]: NOT_EXIT }]));

/** One person still works here: none of their cells is an exit, and a day given beside the file is taken back. */
export const stillWorks = (row: ImportRow): CellRepairs => ({
  [row.source_key]: Object.fromEntries((row.exit_cells ?? []).filter((c) => holdsExit(c) || c.column === "").map((c) => [repairKey(c), c.column ? NOT_EXIT : ""])),
});

/** What a person's changed cells say: a cleared one is no exit, and a cleared day beside the file is taken back. */
export const typedDates = (row: ImportRow, typed: Readonly<Record<string, string>>): CellRepairs => ({
  [row.source_key]: Object.fromEntries(Object.entries(typed).map(([key, text]) => [key, text.trim() || (key === "exit_date" ? "" : NOT_EXIT)])),
});

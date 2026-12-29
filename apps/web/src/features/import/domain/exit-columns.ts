// SPDX-License-Identifier: LicenseRef-Proprietary
// What each exit column of the file holds. An answer lives in the mapping alone, which every reading of the file is made
// from; what a reading was made with comes back on its columns (`day`), so an answer changed since is told by the two.
import type { ImportSheet } from "./contract";
import type { Mapping, SheetMapping } from "./mapping";

type ExitColumn = NonNullable<ImportSheet["exit_columns"]>[number];
export type ExitDay = NonNullable<ExitColumn["day"]>;
export type AskedColumn = ExitColumn & { sheet: string; asked: NonNullable<ExitColumn["asked"]> };
export type ExitQuestion = { key: string; label: string; columns: AskedColumn[] };

const askedOf = (s: ImportSheet): AskedColumn[] =>
  (s.exit_columns ?? []).flatMap((c) => (c.asked ? [{ ...c, asked: c.asked, sheet: s.name }] : []));
const heading = (label: string) => label.replace(/\s/g, "");

/**
 * One question for the columns of one heading in several sheets. Two of one heading in the same sheet, and a column
 * without one, are asked about each on its own.
 */
export function exitQuestions(sheets: readonly ImportSheet[]): ExitQuestion[] {
  const questions = new Map<string, ExitQuestion>();
  for (const columns of sheets.map(askedOf)) {
    for (const c of columns) {
      const label = heading(c.label);
      const alone = !label || columns.filter((other) => heading(other.label) === label).length > 1;
      const key = alone ? JSON.stringify([c.sheet, c.column]) : label;
      questions.set(key, { key, label: c.label.trim(), columns: [...(questions.get(key)?.columns ?? []), c] });
    }
  }
  return [...questions.values()];
}

export const exitAnswer = (mapping: Mapping, c: AskedColumn): ExitDay | null => mapping[c.sheet]?.exit_day?.[c.column] ?? null;

/** The mapping with one answer for each of the columns. */
export const answerExits = (mapping: Mapping, columns: readonly AskedColumn[], day: ExitDay): Mapping =>
  columns.reduce((next, { sheet, column }) => ({ ...next, [sheet]: { ...next[sheet], exit_day: { ...next[sheet]?.exit_day, [column]: day } } }), mapping);

export const exitsAnswered = (s: ImportSheet, mapping: Mapping) => askedOf(s).every((c) => exitAnswer(mapping, c));
/** Whether an answer was changed since the file was read. */
export const exitsChanged = (sheets: readonly ImportSheet[], mapping: Mapping) => sheets.flatMap(askedOf).some((c) => exitAnswer(mapping, c) !== c.day);

/** The sheet's new part of the mapping with the answers of the columns that it still reads as an exit, by the same header row. */
export function keepingExits(next: SheetMapping, s: ImportSheet, mapping: Mapping): SheetMapping {
  const kept = askedOf(s).flatMap((c) => {
    const day = next.header_row === s.header_row && next.columns?.[c.column] === "exit_date" ? exitAnswer(mapping, c) : null;
    return day ? [[c.column, day] as const] : [];
  });
  return kept.length > 0 ? { ...next, exit_day: Object.fromEntries(kept) } : next;
}

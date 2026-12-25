// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ImportSheet } from "./contract";
import type { Mapping } from "./mapping";

type ExitColumn = NonNullable<ImportSheet["exit_columns"]>[number];
export type ExitDay = NonNullable<ExitColumn["day"]>;
export type AskedColumn = { sheet: string; column: string; label: string; asked: NonNullable<ExitColumn["asked"]> };
export type ExitQuestion = { key: string; label: string; columns: AskedColumn[] };
/** What each listed column holds. `own`: said for that column alone, so an answer for its heading leaves it. */
export type ExitAnswers = Readonly<Record<string, { day: ExitDay; own: boolean }>>;

/** A column as the question listed it: read by another header row, the same letter is another column. */
const keyOf = (c: Pick<AskedColumn, "sheet" | "column" | "label">) => JSON.stringify([c.sheet, c.column, c.label]);
const asked = (s: ImportSheet): (AskedColumn & { day: ExitDay | null })[] =>
  (s.exit_columns ?? []).flatMap((c) => (c.asked ? [{ sheet: s.name, column: c.column, label: c.label, asked: c.asked, day: c.day }] : []));
const heading = (label: string) => label.replace(/\s/g, "");

/**
 * One question for the columns of one heading in several sheets. Two of one heading in the same sheet, and a column
 * without one, are asked about each on its own.
 */
export function exitQuestions(sheets: readonly ImportSheet[]): ExitQuestion[] {
  const questions = new Map<string, ExitQuestion>();
  for (const columns of sheets.map(asked)) {
    for (const c of columns) {
      const label = heading(c.label);
      const alone = !label || columns.filter((other) => heading(other.label) === label).length > 1;
      const key = alone ? keyOf(c) : label;
      questions.set(key, { key, label: c.label.trim(), columns: [...(questions.get(key)?.columns ?? []), c] });
    }
  }
  return [...questions.values()];
}

export const exitAnswer = (answers: ExitAnswers, c: AskedColumn) => answers[keyOf(c)]?.day ?? null;
/** The answer of a question: that of its columns without one of their own, or of all of them. */
export function questionAnswer(answers: ExitAnswers, { columns }: ExitQuestion) {
  const shared = columns.filter((c) => !answers[keyOf(c)]?.own);
  const days = (shared.length > 0 ? shared : columns).map((c) => exitAnswer(answers, c));
  return days.every((day) => day === days[0]) ? days[0]! : null;
}

/** An answer for a question goes to each column that it lists; one that a column has of its own stands, whichever came first. */
export const answerQuestion = (answers: ExitAnswers, { columns }: ExitQuestion, day: ExitDay): ExitAnswers =>
  ({ ...answers, ...Object.fromEntries(columns.filter((c) => !answers[keyOf(c)]?.own).map((c) => [keyOf(c), { day, own: false }])) });
export const answerColumn = (answers: ExitAnswers, c: AskedColumn, day: ExitDay): ExitAnswers => ({ ...answers, [keyOf(c)]: { day, own: true } });

/** The answers this file was last read with. */
export const givenExits = (sheets: readonly ImportSheet[]): ExitAnswers => {
  const days = Object.fromEntries(sheets.flatMap(asked).flatMap((c) => (c.day ? [[keyOf(c), c.day]] : [])));
  return Object.fromEntries(exitQuestions(sheets).flatMap(({ columns }) => {
    const own = columns.some((c) => days[keyOf(c)] !== days[keyOf(columns[0]!)]);
    return columns.flatMap((c) => (days[keyOf(c)] ? [[keyOf(c), { day: days[keyOf(c)]!, own }]] : []));
  }));
};

export const exitsAnswered = (s: ImportSheet, answers: ExitAnswers) => asked(s).every((c) => exitAnswer(answers, c));

/** The mapping with each answer under its column, while the sheet is read by the header row and target it was asked about. */
export function withExitAnswers(mapping: Mapping, sheets: readonly ImportSheet[], answers: ExitAnswers): Mapping {
  const next = { ...mapping };
  for (const s of sheets) {
    const held = { ...mapping[s.name] };
    delete held.exit_day;
    const same = !held.skip && (held.header_row ?? s.header_row) === s.header_row;
    const days = asked(s).flatMap((c) => {
      const day = same && (!held.columns || held.columns[c.column] === "exit_date") ? exitAnswer(answers, c) : null;
      return day ? [[c.column, day] as const] : [];
    });
    if (days.length > 0) next[s.name] = { ...held, exit_day: Object.fromEntries(days) };
    else if (s.name in mapping) next[s.name] = held;
  }
  return next;
}

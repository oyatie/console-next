// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import type { ImportSheet } from "./contract";
import { answerColumn, answerQuestion, exitAnswer, exitQuestions, givenExits, questionAnswer, withExitAnswers, type ExitAnswers, type ExitDay } from "./exit-columns";
import { confirmingSaved, savedMappingSheets } from "./mapping";

const asked = { name: "Synthetic One", date: "2026-03-01", day_before: "2026-02-28", alone: 0 };
type Column = [column: string, label: string, day?: ExitDay | null, ours?: boolean];
/** A sheet whose columns the saved mapping reads, waiting for a confirmation. */
const sheet = (name: string, ...exits: Column[]): ImportSheet => ({
  name, status: "needs_mapping", needs_confirmation: true, rows: 3, header_row: 1,
  columns: [{ column: "A", label: "Name", target: "name", source: "remembered" }, ...exits.map(([column, label]) => ({ column, label: label || "Synthetic", target: "exit_date", source: "remembered" as const }))],
  exit_columns: exits.map(([column, label, day = null, ours = false]) => ({ column, label, day, ...(ours ? {} : { asked }) })),
});
const at = (question: { columns: { sheet: string; column: string }[] }) => question.columns.map((c) => `${c.sheet}:${c.column}`);
const days = (file: ImportSheet[], answers: ExitAnswers) => exitQuestions(file).flatMap((q) => q.columns).map((c) => exitAnswer(answers, c));

test("a heading of several sheets is one question; one twice in a sheet, or none, is asked about by column", () => {
  const file = [
    sheet("Jan", ["C", "Left on"], ["D", "Insured until"], ["E", ""]),
    sheet("Feb", ["B", " Left  on "], ["C", "left on"], ["E", ""], ["F", "Last working day", "last_day", true]),
    sheet("Mar", ["C", "Left on"], ["D", "Left on"]),
    sheet("Apr", ["C", "Left on"]),
  ];
  expect(exitQuestions(file).map((q) => [q.label, at(q)])).toEqual([
    ["Left on", ["Jan:C", "Feb:B", "Apr:C"]], ["Insured until", ["Jan:D"]], ["", ["Jan:E"]], ["left on", ["Feb:C"]], ["", ["Feb:E"]],
    ["Left on", ["Mar:C"]], ["Left on", ["Mar:D"]],
  ]);
});

test("one press answers each listed column, and an answer of one column's own stands whichever came first", () => {
  const file = [sheet("Jan", ["C", "Left on"]), sheet("Feb", ["B", "Left on"], ["D", "Insured until"]), sheet("Mar", ["C", "Left on"])];
  const q = exitQuestions(file)[0]!;
  const feb = q.columns[1]!;
  const after = answerColumn(answerQuestion({}, q, "last_day"), feb, "day_after");
  const before = answerQuestion(answerColumn({}, feb, "day_after"), q, "last_day");
  expect(after).toEqual(before);
  expect(days(file, after)).toEqual(["last_day", "day_after", "last_day", null]);
  // The question shows the answer it gave, and gives another one to the same columns.
  expect(questionAnswer(after, q)).toBe("last_day");
  expect(days(file, answerQuestion(after, q, "not_exit"))).toEqual(["not_exit", "day_after", "not_exit", null]);
  // A sheet with another column still open waits, and the others are confirmed with their own answers.
  expect(savedMappingSheets(file, after).map((s) => s.name)).toEqual(["Jan", "Mar"]);
  const mapping = withExitAnswers(confirmingSaved({}, [file[0]!]), file, after);
  expect(mapping.Jan).toEqual({ header_row: 1, columns: { A: "name", C: "exit_date" }, exit_day: { C: "last_day" } });
  expect(mapping.Feb).toEqual({ exit_day: { B: "day_after" } });
});

test("a column that the question did not list keeps its question", () => {
  const file = [sheet("Jan", ["C", "Left on"])];
  const answers = answerQuestion({}, exitQuestions(file)[0]!, "last_day");
  // Another sheet read with the heading later, and the same letter under another header row.
  const next = [...file, sheet("Feb", ["C", "Left on"]), sheet("Jan", ["C", "Insured until"])];
  expect(days(next, answers)).toEqual(["last_day", null, null]);
  expect(questionAnswer(answers, exitQuestions(next)[0]!)).toBeNull();
});

test("the answers a file was read with are taken up as they were given", () => {
  const same = [sheet("Jan", ["C", "Left on", "last_day"]), sheet("Feb", ["C", "Left on", "last_day"])];
  expect(days(same, answerQuestion(givenExits(same), exitQuestions(same)[0]!, "not_exit"))).toEqual(["not_exit", "not_exit"]);
  const apart = [sheet("Jan", ["C", "Left on", "last_day"]), sheet("Feb", ["C", "Left on", "day_after"])];
  expect(days(apart, answerQuestion(givenExits(apart), exitQuestions(apart)[0]!, "not_exit"))).toEqual(["last_day", "day_after"]);
});

test("an answer goes only with the column it was given for", () => {
  const file = [sheet("Jan", ["C", "Left on", "last_day"], ["D", "Insured until", "not_exit"])];
  const sent = (held: object) => withExitAnswers({ Jan: held }, file, givenExits(file)).Jan;
  const columns = { A: "name", C: "exit_date", D: "exit_date" };
  expect(sent({ header_row: 1, columns })).toEqual({ header_row: 1, columns, exit_day: { C: "last_day", D: "not_exit" } });
  // Read as another field, by another header row or not at all, a column takes no answer along.
  const other = { header_row: 1, columns: { ...columns, C: "hire_date" } };
  expect(sent({ ...other, exit_day: { C: "last_day" } })).toEqual({ ...other, exit_day: { D: "not_exit" } });
  expect(sent({ header_row: 2, columns, exit_day: { C: "last_day" } })).toEqual({ header_row: 2, columns });
  expect(sent({ skip: true })).toEqual({ skip: true });
});

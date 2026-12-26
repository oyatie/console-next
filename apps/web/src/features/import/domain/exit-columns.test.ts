// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import type { ImportSheet } from "./contract";
import { answerExits, exitAnswer, exitQuestions, exitsChanged, keepingExits, type ExitDay } from "./exit-columns";
import { confirmingSaved, savedMappingSheets, type Mapping } from "./mapping";

const asked = { name: "Synthetic One", date: "2026-03-01", day_before: "2026-02-28", alone: 0 };
type Column = [column: string, label: string, day?: ExitDay | null, ours?: boolean];
/** A sheet whose columns the saved mapping reads, waiting for a confirmation. */
const sheet = (name: string, ...exits: Column[]): ImportSheet => ({
  name, status: "needs_mapping", needs_confirmation: true, rows: 3, header_row: 1,
  columns: [{ column: "A", label: "Name", target: "name", source: "remembered" }, ...exits.map(([column, label]) => ({ column, label: label || "Synthetic", target: "exit_date", source: "remembered" as const }))],
  exit_columns: exits.map(([column, label, day = null, ours = false]) => ({ column, label, day, ...(ours ? {} : { asked }) })),
});
const at = (question: { columns: { sheet: string; column: string }[] }) => question.columns.map((c) => `${c.sheet}:${c.column}`);
const days = (file: ImportSheet[], mapping: Mapping) => exitQuestions(file).flatMap((q) => q.columns).map((c) => exitAnswer(mapping, c));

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

test("one press answers every listed column, and one sheet can be answered on its own after it", () => {
  const file = [sheet("Jan", ["C", "Left on"]), sheet("Feb", ["B", "Left on"], ["D", "Insured until"]), sheet("Mar", ["C", "Left on"])];
  const { columns } = exitQuestions(file)[0]!;
  const mapping = answerExits(answerExits({}, columns, "last_day"), [columns[1]!], "day_after");
  expect(days(file, mapping)).toEqual(["last_day", "day_after", "last_day", null]);
  expect(days(file, answerExits(mapping, columns, "not_exit"))).toEqual(["not_exit", "not_exit", "not_exit", null]);
  // A sheet with another column still open waits, and the others are confirmed with their own answers.
  expect(savedMappingSheets(file, mapping).map((s) => s.name)).toEqual(["Jan", "Mar"]);
  const confirmed = confirmingSaved(mapping, [file[0]!]);
  expect(confirmed.Jan).toEqual({ header_row: 1, columns: { A: "name", C: "exit_date" }, exit_day: { C: "last_day" } });
  expect(confirmed.Feb).toEqual({ exit_day: { B: "day_after" } });
});

test("an answer changed since the file was read is told by what it was read with", () => {
  const read = [sheet("Jan", ["C", "Left on", "last_day"]), sheet("Feb", ["C", "Left on", "day_after"])];
  const mapping: Mapping = { Jan: { exit_day: { C: "last_day" } }, Feb: { exit_day: { C: "day_after" } } };
  expect(exitsChanged(read, mapping)).toBe(false);
  expect(exitsChanged(read, answerExits(mapping, exitQuestions(read)[0]!.columns, "last_day"))).toBe(true);
});

test("a sheet mapped again keeps the answers of the columns it still reads as an exit", () => {
  const jan = sheet("Jan", ["C", "Left on", "last_day"], ["D", "Insured until", "not_exit"]);
  const mapping: Mapping = { Jan: { exit_day: { C: "last_day", D: "not_exit" } } };
  const columns = { A: "name", C: "exit_date", D: "exit_date" };
  const kept = (next: object) => keepingExits(next, jan, mapping);
  expect(kept({ header_row: 1, columns })).toEqual({ header_row: 1, columns, exit_day: { C: "last_day", D: "not_exit" } });
  // Read as another field, by another header row or not at all, a column takes no answer along.
  const other = { header_row: 1, columns: { ...columns, C: "hire_date" } };
  expect(kept(other)).toEqual({ ...other, exit_day: { D: "not_exit" } });
  expect(kept({ header_row: 2, columns })).toEqual({ header_row: 2, columns });
  expect(kept({ skip: true })).toEqual({ skip: true });
});

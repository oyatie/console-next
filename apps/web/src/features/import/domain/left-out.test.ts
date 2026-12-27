// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import type { ImportSheet } from "./contract";
import { columnName, leftOut } from "./left-out";
import { confirmingSaved, draftOf, problemColumns, savedMappingSheets, type Answers, type Draft } from "./mapping";

const column = (letter: string, label: string, target: string | null) => ({ column: letter, label, target, source: "remembered", filled: 2 });
const known = (letter: string, heading: string, field: string) => ({ column: letter, heading, catalogue_target: field });
const sheet: ImportSheet = {
  name: "Roster", status: "needs_mapping", needs_confirmation: true, rows: 2, header_row: 1,
  header_candidates: [{ row: 2, cells: [{ column: "A", label: "Kim" }, { column: "B", label: "" }, { column: "C", label: "••••" }] }],
  columns: [
    column("A", "Name", "name"), column("B", "Locker", null), column("C", "Mobile", null), column("D", "Phone", null), column("E", "Hired", "hire_date"),
    column("F", "Joined", null), column("G", "Licence 1", null), column("H", "Licence 2", null), column("I", "Row note", null),
  ],
  left_out: [
    { column: "B", heading: "Locker" }, known("C", "Mobile", "phone"), known("D", "Phone", "phone"), known("F", "Joined", "hire_date"),
    known("G", "Licence 1", "qualifications"), known("H", "Licence 2", "qualifications"),
  ],
};
const start = draftOf(sheet);
const answered = (columns: Answers["columns"], header_row?: number) => draftOf(sheet, undefined, { columns, header_row });
const offered = (d: Draft) => leftOut(sheet, d).known.map((k) => [k.heading, k.taken]);

test("a heading whose field nothing else brings stands first and can be taken, each of several where the field takes several", () => {
  // Another column has the hire date. The server does not name the last column, so it is not named here either.
  expect(leftOut(sheet, start).headings).toEqual(["Mobile", "Phone", "Licence 1", "Licence 2", "Locker", "Joined"]);
  expect(offered(start)).toEqual([["Mobile", false], ["Phone", false], ["Licence 1", false], ["Licence 2", false]]);

  const taken = answered({ C: "phone", G: "qualifications" });
  expect(offered(taken)).toEqual([["Mobile", true], ["Licence 1", true], ["Licence 2", false]]);
  expect(leftOut(sheet, taken).headings).toEqual(["Licence 2", "Locker", "Phone", "Joined"]);
  expect(savedMappingSheets([sheet])).toEqual([sheet]);
  expect(confirmingSaved({}, [sheet], new Map([["Roster", { columns: { C: "phone", G: "qualifications" } }]])).Roster!.columns).toEqual({ A: "name", B: null, C: "phone", D: null, E: "hire_date", F: null, G: "qualifications", H: null, I: null });
});

test("what is chosen in the sheet's columns is named the same way", () => {
  // Imported as another field: neither left out nor offered. A column that was imported and is not any more: left out.
  const d = answered({ C: "job", E: null });
  expect(leftOut(sheet, d).headings).toEqual(["Phone", "Joined", "Licence 1", "Licence 2", "Locker", "Hired"]);
  expect(offered(d)).toEqual([["Phone", false], ["Joined", false], ["Licence 1", false], ["Licence 2", false]]);
  // Under another header row only that row's cells are known.
  expect(leftOut(sheet, answered({ A: "name" }, 2))).toEqual({ headings: ["••••"], known: [] });
  expect(leftOut({ ...sheet, left_out: undefined }, start)).toEqual({ headings: [], known: [] });
});

test("the columns that have one field between them are named, by a letter where the heading does not tell them apart or may not be shown", () => {
  const named = (d: Draft, problem: "duplicate" | "name" = "duplicate") => problemColumns(d, problem).map((c) => columnName(sheet, d, c.column));
  const alike = { ...start, columns: start.columns.map((c) => (c.column === "D" ? { ...c, label: "Mobile" } : c)) };
  expect(named(start)).toEqual([]);
  expect(named(answered({ B: "name", I: "name", F: "hire_date" }))).toEqual(["Name", "Locker", "I"]);
  expect(named(answered({ G: "qualifications", H: "qualifications" }))).toEqual([]);
  expect(named(answered({ B: "name" }), "name")).toEqual([]);
  const twice: ImportSheet = { ...sheet, left_out: sheet.left_out!.map((x) => (x.column === "D" ? { ...x, heading: "Mobile" } : x)) };
  expect(["B", "C", "D"].map((c) => columnName(twice, alike, c))).toEqual(["Locker", "C (Mobile)", "D (Mobile)"]);
  expect(["A", "B"].map((c) => columnName(sheet, answered({}, 2), c))).toEqual(["Kim", "B"]);
});

// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import type { ImportSheet } from "./contract";
import { leftOut } from "./left-out";
import { confirmingSaved, draftOf, savedMappingSheets, withHeaderRow, withTarget, type Draft } from "./mapping";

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
const offered = (d: Draft) => leftOut(sheet, d).known.map((k) => [k.heading, k.taken]);

test("a heading whose field nothing else brings stands first and can be taken, each of several where the field takes several", () => {
  // Another column has the hire date. The server does not name the last column, so it is not named here either.
  expect(leftOut(sheet, start).headings).toEqual(["Mobile", "Phone", "Licence 1", "Licence 2", "Locker", "Joined"]);
  expect(offered(start)).toEqual([["Mobile", false], ["Phone", false], ["Licence 1", false], ["Licence 2", false]]);

  const taken = withTarget(withTarget(start, "C", "phone"), "G", "qualifications");
  expect(offered(taken)).toEqual([["Mobile", true], ["Licence 1", true], ["Licence 2", false]]);
  expect(leftOut(sheet, taken).headings).toEqual(["Licence 2", "Locker", "Phone", "Joined"]);
  expect(savedMappingSheets([sheet])).toEqual([sheet]);
  expect(confirmingSaved({}, [sheet], new Map([["Roster", taken]])).Roster!.columns).toEqual({ A: "name", B: null, C: "phone", D: null, E: "hire_date", F: null, G: "qualifications", H: null, I: null });
});

test("what is chosen in the sheet's columns is named the same way", () => {
  // Imported as another field: neither left out nor offered. A column that was imported and is not any more: left out.
  const d = withTarget(withTarget(start, "C", "job"), "E", null);
  expect(leftOut(sheet, d).headings).toEqual(["Phone", "Joined", "Licence 1", "Licence 2", "Locker", "Hired"]);
  expect(offered(d)).toEqual([["Phone", false], ["Joined", false], ["Licence 1", false], ["Licence 2", false]]);
  // Under another header row only that row's cells are known.
  expect(leftOut(sheet, withTarget(withHeaderRow(sheet, start, 2), "A", "name"))).toEqual({ headings: ["••••"], known: [] });
  expect(leftOut({ ...sheet, left_out: undefined }, start)).toEqual({ headings: [], known: [] });
});

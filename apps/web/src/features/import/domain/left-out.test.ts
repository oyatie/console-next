// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import type { ImportSheet } from "./contract";
import { answerColumn, leftOut } from "./left-out";
import { confirmingSaved, savedMappingSheets, type Mapping } from "./mapping";

const column = (letter: string, label: string, target: string | null) => ({ column: letter, label, target, source: "remembered", filled: 2 });
const sheet: ImportSheet = {
  name: "Roster", status: "needs_mapping", needs_confirmation: true, rows: 2, header_row: 1,
  columns: [column("A", "Name", "name"), column("B", "Locker", null), column("C", "Mobile", null), column("D", "Phone", null), column("E", "Hired", "hire_date"), column("F", "Joined", null)],
  left_out: [
    { column: "B", heading: "Locker" },
    { column: "C", heading: "Mobile", catalogue_target: "phone" },
    { column: "D", heading: "Phone", catalogue_target: "phone" },
    { column: "F", heading: "Joined", catalogue_target: "hire_date" },
  ],
};

test("a heading whose field nothing else brings stands first and can be taken in one answer", () => {
  const mobile = { column: "C", heading: "Mobile", field: "phone" };
  const phone = { column: "D", heading: "Phone", field: "phone", taken: false };
  // Another column of the sheet has the hire date.
  expect(leftOut(sheet)).toEqual({ headings: ["Mobile", "Phone", "Locker", "Joined"], known: [{ ...mobile, taken: false }, phone] });

  // One of the two is taken: the other is a column without a field of its own, and nothing is confirmed yet.
  const taken = answerColumn({ Other: { skip: true } }, sheet, "C", "phone");
  expect(taken).toEqual({ Other: { skip: true }, Roster: { header_row: 1, columns: { C: "phone" } } });
  expect(leftOut(sheet, taken.Roster)).toEqual({ headings: ["Locker", "Phone", "Joined"], known: [{ ...mobile, taken: true }] });
  expect(savedMappingSheets([sheet], taken)).toEqual([sheet]);
  expect(confirmingSaved(taken, [sheet]).Roster).toEqual({ header_row: 1, columns: { A: "name", B: null, C: "phone", D: null, E: "hire_date", F: null } });

  expect(leftOut(sheet, answerColumn(taken, sheet, "C", null).Roster)).toEqual(leftOut(sheet));
});

test("the answer keeps what was said of the sheet before", () => {
  const held: Mapping = { Roster: { header_row: 1, columns: { B: null }, exit_day: { E: "last_day" } } };
  expect(answerColumn(held, sheet, "C", "phone").Roster).toEqual({ header_row: 1, columns: { B: null, C: "phone" }, exit_day: { E: "last_day" } });
  expect(leftOut({ ...sheet, left_out: undefined })).toEqual({ headings: [], known: [] });
});

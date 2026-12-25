// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import type { ImportRow } from "./contract";
import { allWork, exitGroups, stillWorks, typedDates, type ExitCell } from "./exit-cells";

const cell = (column: string, text: string, more: Partial<ExitCell> = {}): ExitCell => ({ column, label: `Head ${column}`, text, day: "last_day", last: null, ...more });
const row = (n: number, outcome: ImportRow["outcome"], ...exit_cells: ExitCell[]) => ({ source_key: `k${n}`, sheet: "Staff", row: n, name: `Synthetic ${n}`, outcome, exit_cells }) as ImportRow;
const shown = (rows: ImportRow[]) => exitGroups(rows).map((g) => [g.label, g.text, g.people.map((p) => [p.row.source_key, p.text])]);

test("text that is no date is grouped by column and text, and dates that are no exit by column alone", () => {
  const rows = [
    row(1, "insert", cell("E", "2027-01-01", { day: "not_exit" })),
    row(2, "refused", cell("D", "here"), cell("E", "2027-02-01", { day: "not_exit" })),
    row(3, "refused", cell("D", "here"), cell("C", "2026-02-28", { last: "2026-02-28" })),
    row(4, "refused", cell("D", "-"), cell("C", "here")),
    // Held for two days that disagree, or by an answer of their own: neither is in a text's group.
    row(5, "refused", cell("C", "2026-02-28", { last: "2026-02-28" }), cell("D", "2026-03-31", { last: "2026-03-31" })),
    row(6, "refused", cell("D", "here", { answer: "2026-02-28", last: "2026-02-28" }), cell("C", "2026-01-01", { last: "2026-01-01" })),
    row(7, "update", cell("E", "2027-01-01", { day: "not_exit" }), cell("D", "here", { answer: "not_exit" })),
    row(8, "excluded"),
  ];
  expect(shown(rows)).toEqual([
    ["Head D", "here", [["k2", "here"], ["k3", "here"]]],
    ["Head D", "-", [["k4", "-"]]],
    ["Head C", "here", [["k4", "here"]]],
    ["Head E", null, [["k1", "2027-01-01"], ["k7", "2027-01-01"]]],
    ["Head D", null, [["k7", "here"]]],
  ]);
  expect(allWork(exitGroups(rows)[0]!)).toEqual({ k2: { "exit_date:D": "not_exit" }, k3: { "exit_date:D": "not_exit" } });
});

test("one person's answers go to the cells that say an exit, or beside the file", () => {
  const held = row(1, "refused", cell("C", "here"), cell("D", "2026-02-28", { last: "2026-02-28" }), cell("E", "2027-01-01", { day: "not_exit" }), cell("", "2026-03-31"));
  expect(stillWorks(held)).toEqual({ k1: { "exit_date:C": "not_exit", "exit_date:D": "not_exit", exit_date: "" } });
  expect(typedDates(held, { "exit_date:C": " 2026-02-28 ", "exit_date:D": " ", exit_date: "" })).toEqual({ k1: { "exit_date:C": "2026-02-28", "exit_date:D": "not_exit", exit_date: "" } });
});

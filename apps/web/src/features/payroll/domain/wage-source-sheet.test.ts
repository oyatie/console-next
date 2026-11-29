// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { parseWageSheet, sourceHeaders } from "./wage-source-sheet";

const row = ['00000000-0000-4000-8000-000000000201', '0031', '0', '"PAY, JUNE"', '3000000', 'NTS-V1', '74350', '7430', '2800000', '', '200000', '', ''];
const sheet = (...rows: string[][]) => "\uFEFF" + [sourceHeaders, ...rows].map(c => c.join(",")).join("\r\n");
test("quoted references, employee number padding and blank amounts survive the CSV import", () => {
  const result = parseWageSheet(sheet(row));
  expect(result).toMatchObject({ rows: [{ employee_number: "0031", expected_revision: 0, source_ref: "PAY, JUNE",
    payroll: { base_pay_won: 2800000, meal_allowance_won: 200000, nts_tax_row: { local_income_tax_won: 7430 } } }] });
  if ("rows" in result) expect(result.rows[0]!.payroll).not.toHaveProperty("overtime_pay_won");
});
test("a repeated employee or malformed amount invalidates the whole sheet", () => {
  expect(parseWageSheet(sheet(row, row))).toEqual({ invalidRow: 3 });
  for (const amount of ["N/A", "2.50", "-1", "9007199254740992", "3000001"]) {
    const cells = [...row];
    cells[8] = amount;
    expect(parseWageSheet(sheet(cells))).toEqual({ invalidRow: 2 });
  }
});

test("multiple work intervals share a wage row only when its source and pay figures agree", () => {
  const entry = "00000000-0000-4000-8000-000000000202";
  const evidence = "00000000-0000-4000-8000-000000000203";
  const item = (date: string, source = row) => [...source, "3000000", date, "1080", "1140", entry, "DECISION", evidence, "OVERTIME", "50000", "50000"];
  const first = item("2026-06-02");
  const second = item("2026-06-03");
  const parsed = parseWageSheet(sheet(first, second));
  expect(parsed).toMatchObject({ rows: [{ reconciliation: { items: [
    { work: { work_date: "2026-06-02", evidence_id: evidence } }, { work: { work_date: "2026-06-03", entry_id: entry } },
  ] } }] });
  const revised = [...row];
  revised[3] = "OTHER-SOURCE";
  expect(parseWageSheet(sheet(first, item("2026-06-03", revised)))).toEqual({ invalidRow: 3 });
  expect(parseWageSheet(sheet(first, [...row, "3000000"]))).toEqual({ invalidRow: 3 });
});

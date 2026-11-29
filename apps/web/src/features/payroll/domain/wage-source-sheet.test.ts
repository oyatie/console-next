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

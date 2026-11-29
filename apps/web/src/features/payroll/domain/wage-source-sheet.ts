// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";
import { readDelimited } from "../../../lib/pure/sheet-text";

export type WageSource = components["schemas"]["PayrollWageSourceInput"];
const optionalAmounts = ["base_pay_won", "overtime_pay_won", "meal_allowance_won", "taxable_won", "pension_standard_monthly_income_won"] as const;
export const sourceHeaders = ["employee_id", "employee_number", "expected_revision", "source_ref", "monthly_gross_pay_won",
  "table_version", "monthly_income_tax_won", "local_income_tax_won", ...optionalAmounts] as const;

export function parseWageSheet(raw: string): { rows: WageSource[] } | { invalidRow: number } {
  const [header, ...records] = readDelimited(raw.replace(/^\uFEFF/, ""), { delimiter: "," });
  if (!header || header.length !== sourceHeaders.length || !sourceHeaders.every(key => header.includes(key))) return { invalidRow: 1 };
  const rows: WageSource[] = [];
  const seen = new Set<string>();
  for (const [index, cells] of records.entries()) {
    if (cells.every(cell => !cell.trim())) continue;
    const field = (key: typeof sourceHeaders[number]) => (cells[header.indexOf(key)] ?? "").trim();
    const integer = (key: typeof sourceHeaders[number]) => /^\d+$/.test(field(key)) ? Number(field(key)) : NaN;
    const employee_id = field("employee_id").toLowerCase();
    const source_ref = field("source_ref");
    const table_version = field("table_version");
    const expected_revision = integer("expected_revision");
    const gross = integer("monthly_gross_pay_won");
    const income = integer("monthly_income_tax_won");
    const local = integer("local_income_tax_won");
    const optional = Object.fromEntries(optionalAmounts.filter(key => field(key)).map(key => [key, integer(key)]));
    if (cells.length !== header.length || rows.length >= 1000 || seen.has(employee_id)
      || !/^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/.test(employee_id)
      || !source_ref || [...source_ref].length > 200 || !table_version || [...table_version].length > 120
      || expected_revision > 2147483647 || ![expected_revision, gross, income, local, ...Object.values(optional)].every(Number.isSafeInteger)
      || (optional.base_pay_won ?? 0) + (optional.overtime_pay_won ?? 0) + (optional.meal_allowance_won ?? 0) > gross
      || (optional.taxable_won ?? 0) > gross) return { invalidRow: index + 2 };
    seen.add(employee_id);
    rows.push({ employee_id, employee_number: field("employee_number") || null, expected_revision, source_ref, payroll: {
      monthly_gross_pay_won: gross, ...optional,
      nts_tax_row: { table_version, monthly_income_tax_won: income, local_income_tax_won: local },
    } });
  }
  return rows.length ? { rows } : { invalidRow: 2 };
}

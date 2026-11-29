// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";
import { readDelimited } from "../../../lib/pure/sheet-text";

import { overtimeHeaders, readReconciliation, uuidPattern } from "./overtime-source-sheet";

export type WageSource = components["schemas"]["PayrollWageSourceInput"];
const optionalAmounts = ["base_pay_won", "overtime_pay_won", "meal_allowance_won", "taxable_won", "pension_standard_monthly_income_won"] as const;
const wageHeaders = ["employee_id", "employee_number", "expected_revision", "source_ref", "monthly_gross_pay_won",
  "table_version", "monthly_income_tax_won", "local_income_tax_won", ...optionalAmounts] as const;
export const sourceHeaders = [...wageHeaders, ...overtimeHeaders] as const;

export function parseWageSheet(raw: string): { rows: WageSource[] } | { invalidRow: number } {
  const [header, ...records] = readDelimited(raw.replace(/^\uFEFF/, ""), { delimiter: "," });
  if (!header || ![wageHeaders, sourceHeaders].some(keys => header.length === keys.length && keys.every(key => header.includes(key)))) return { invalidRow: 1 };
  const rows: WageSource[] = [];
  const employees = new Map<string, WageSource>();
  let count = 0;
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
    const reconciliation = readReconciliation(employee_id, field);
    if (cells.length < wageHeaders.length || cells.length > header.length || ++count > 1000 || reconciliation === false
      || !uuidPattern.test(employee_id)
      || !source_ref || [...source_ref].length > 200 || !table_version || [...table_version].length > 120
      || expected_revision > 2147483647 || ![expected_revision, gross, income, local, ...Object.values(optional)].every(Number.isSafeInteger)
      || (optional.base_pay_won ?? 0) + (optional.overtime_pay_won ?? 0) + (optional.meal_allowance_won ?? 0) > gross
      || (optional.taxable_won ?? 0) > gross) return { invalidRow: index + 2 };
    const source: WageSource = { employee_id, employee_number: field("employee_number") || null, expected_revision, source_ref, payroll: {
      monthly_gross_pay_won: gross, ...optional,
      nts_tax_row: { table_version, monthly_income_tax_won: income, local_income_tax_won: local },
    }, ...(reconciliation ? { reconciliation } : {}) };
    const prior = employees.get(employee_id);
    if (!prior) {
      employees.set(employee_id, source);
      rows.push(source);
    } else {
      if (!reconciliation?.items.length || !prior.reconciliation?.items.length
        || prior.reconciliation.imported_gross_won !== reconciliation.imported_gross_won
        || prior.source_ref !== source_ref || prior.employee_number !== source.employee_number || prior.expected_revision !== expected_revision
        || JSON.stringify(prior.payroll) !== JSON.stringify(source.payroll)) return { invalidRow: index + 2 };
      prior.reconciliation.items.push(...reconciliation.items);
    }
  }
  return rows.length ? { rows } : { invalidRow: 2 };
}

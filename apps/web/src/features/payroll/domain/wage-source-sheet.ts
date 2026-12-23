// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";
import { readDelimited } from "../../../lib/pure/sheet-text";

import { deductionHeaders, readRegister, registerHeaders } from "./register-sheet";
import { earningHeaders, mergeSource, readEarning } from "./earnings-sheet";
import { employerHeaders, readEmployerInsurance } from "./employer-insurance-sheet";
import { annexHeaders, readTaxSource } from "./annex-source-sheet";
import { overtimeHeaders, readReconciliation, uuidPattern } from "./overtime-source-sheet";

export type WageSource = components["schemas"]["PayrollWageSourceInput"];
const optionalAmounts = ["base_pay_won", "overtime_pay_won", "meal_allowance_won", "taxable_won", "pension_standard_monthly_income_won"] as const;
const wageHeaders = ["employee_id", "employee_number", "expected_revision", "source_ref", "monthly_gross_pay_won",
  "table_version", "monthly_income_tax_won", "local_income_tax_won", ...optionalAmounts] as const;
const priorHeaders = [...wageHeaders, ...overtimeHeaders] as const;
const withholdingHeaders = [...priorHeaders, ...annexHeaders] as const;
const assessmentHeaders = [...withholdingHeaders, ...employerHeaders] as const;
const itemizedHeaders = [...assessmentHeaders, ...earningHeaders, ...registerHeaders] as const;
const deductionSheetHeaders = [...itemizedHeaders, ...deductionHeaders] as const;
const quantityHeaders = [...deductionSheetHeaders, "earning_units_divisor"] as const;
export const sourceHeaders = [...quantityHeaders, "time_offset_for"] as const;

export function parseWageSheet(raw: string): { rows: WageSource[] } | { invalidRow: number } {
  const [header, ...records] = readDelimited(raw.replace(/^\uFEFF/, ""), { delimiter: "," });
  if (!header || ![wageHeaders, priorHeaders, withholdingHeaders, assessmentHeaders, itemizedHeaders, deductionSheetHeaders, quantityHeaders, sourceHeaders].some(keys => header.length === keys.length && keys.every(key => header.includes(key)))) return { invalidRow: 1 };
  const rows: WageSource[] = [];
  const employees = new Map<string, WageSource>();
  const offsets: { source: WageSource; target: string; row: number }[] = [];
  let count = 0;
  for (const [index, cells] of records.entries()) {
    if (cells.every(cell => !cell.trim())) continue;
    const field = (key: typeof sourceHeaders[number]) => (cells[header.indexOf(key)] ?? "").trim();
    const integer = (key: typeof sourceHeaders[number]) => /^\d+$/.test(field(key)) ? Number(field(key)) : NaN;
    const employee_id = field("employee_id").toLowerCase();
    const source_ref = field("source_ref");
    const expected_revision = integer("expected_revision");
    const prior = employees.get(employee_id);
    const earnings = readEarning(field);
    const expected = readRegister(field);
    const gross = field("monthly_gross_pay_won") ? integer("monthly_gross_pay_won") : undefined;
    if (expected === false || earnings === false || (gross === undefined && !earnings && !prior?.payroll.earnings)) return { invalidRow: index + 2 };
    const optional = Object.fromEntries(optionalAmounts.filter(key => field(key)).map(key => [key, integer(key)]));
    const employer = readEmployerInsurance(field);
    const tax = readTaxSource(field, gross, optional.taxable_won);
    const reconciliation = readReconciliation(employee_id, field);
    if (cells.length < wageHeaders.length || cells.length > header.length || ++count > 1000 || reconciliation === false
      || !uuidPattern.test(employee_id)
      || !source_ref || [...source_ref].length > 200 || employer === false || !tax
      || expected_revision > 2147483647 || ![expected_revision, ...Object.values(optional)].every(Number.isSafeInteger)
      || (gross !== undefined && (!Number.isSafeInteger(gross) || (optional.base_pay_won ?? 0) + (optional.overtime_pay_won ?? 0) + (optional.meal_allowance_won ?? 0) > gross
      || (optional.taxable_won ?? 0) > gross))) return { invalidRow: index + 2 };
    const source: WageSource = { employee_id, employee_number: field("employee_number") || null, expected_revision, source_ref, payroll: {
      ...(gross === undefined ? {} : { monthly_gross_pay_won: gross }), ...optional,
      ...(earnings ? { earnings } : {}), ...(expected ? { expected_register: expected } : {}),
      ...tax, ...(employer ? { employer_insurance: employer } : {}),
    }, ...(reconciliation ? { reconciliation } : {}) };
    const target = earnings?.items[0]?.time_offset_for;
    if (target) offsets.push({ source: prior ?? source, target, row: index + 2 });
    if (!prior) {
      employees.set(employee_id, source);
      rows.push(source);
    } else if (!mergeSource(prior, source)) return { invalidRow: index + 2 };
  }
  // A target may appear later in the sheet, but always belongs to this employee.
  for (const { source, target, row } of offsets) {
    const base = source.payroll.earnings?.items.find(item => item.code === target);
    if (source.payroll.base_pay_won === undefined || base?.bucket !== "BASE" || base.time_offset_for) return { invalidRow: row };
  }
  return rows.length ? { rows } : { invalidRow: 2 };
}

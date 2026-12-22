// SPDX-License-Identifier: LicenseRef-Proprietary
import type { WageSource } from "./wage-source-sheet";

export const registerHeaders = ["expected_gross_won", "expected_deductions_won", "expected_net_won"] as const;
export const deductionHeaders = [
  "expected_national_pension_won", "expected_health_insurance_won", "expected_long_term_care_won",
  "expected_employment_insurance_won", "expected_income_tax_won", "expected_local_income_tax_won",
  "expected_provisional_settlement_won", "expected_other_deductions_won",
] as const;

type Register = NonNullable<WageSource["payroll"]["expected_register"]>;
type Column = typeof registerHeaders[number] | typeof deductionHeaders[number];

export function readRegister(field: (column: Column) => string): Register | false | undefined {
  const detailed = deductionHeaders.some(key => field(key));
  if (!detailed && registerHeaders.every(key => !field(key))) return undefined;
  const gross = field("expected_gross_won");
  const deductions = field("expected_deductions_won");
  const net = field("expected_net_won");
  if (!/^\d+$/.test(gross) || !/^\d+$/.test(deductions) || !/^-?\d+$/.test(net)
    || ![gross, deductions, net].map(Number).every(Number.isSafeInteger)
    || Number(gross) - Number(deductions) !== Number(net)) return false;
  const result: Register = { gross_won: Number(gross), deductions_won: Number(deductions), net_won: Number(net) };
  if (detailed) {
    const values = deductionHeaders.map(key => field(key));
    if (!values.every(n => /^-?\d+$/.test(n) && Number.isSafeInteger(Number(n)))) return false;
    if (values.reduce((sum, n) => sum + BigInt(n), 0n) !== BigInt(deductions)) return false;
    result.deductions = {
      national_pension_won: Number(field("expected_national_pension_won")),
      health_insurance_won: Number(field("expected_health_insurance_won")),
      long_term_care_won: Number(field("expected_long_term_care_won")),
      employment_insurance_won: Number(field("expected_employment_insurance_won")),
      income_tax_won: Number(field("expected_income_tax_won")),
      local_income_tax_won: Number(field("expected_local_income_tax_won")),
      provisional_settlement_won: Number(field("expected_provisional_settlement_won")),
      other_deductions_won: Number(field("expected_other_deductions_won")),
    };
  }
  return result;
}

// SPDX-License-Identifier: LicenseRef-Proprietary
import { t, type MessageId } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { buttonClass } from "../../../ui/button/button-class";
import { Banner } from "../../../ui/banner/banner";
import { KeyValue } from "../../../ui/key-value/key-value";
import type { WageSource } from "../domain/wage-source-sheet";

type Register = NonNullable<WageSource["payroll"]["expected_register"]>;
type Split = NonNullable<Register["deductions"]>;

const summary = {
  gross_won: "payroll.run.col.grossTotal",
  deductions_won: "payroll.run.col.deductionsTotal",
  net_won: "payroll.run.col.netPay",
} as const satisfies Record<Exclude<keyof Register, "deductions">, MessageId>;

const breakdown = {
  national_pension_won: "payslip.deduction.NATIONAL_PENSION",
  health_insurance_won: "payslip.deduction.HEALTH_INSURANCE",
  long_term_care_won: "payslip.deduction.LONG_TERM_CARE",
  employment_insurance_won: "payslip.deduction.EMPLOYMENT_INSURANCE",
  income_tax_won: "payslip.deduction.INCOME_TAX",
  local_income_tax_won: "payslip.deduction.LOCAL_INCOME_TAX",
  provisional_settlement_won: "payslip.deduction.PROVISIONAL_SETTLEMENT",
  other_deductions_won: "payrollRun.source.otherDeductions",
} as const satisfies Record<keyof Split, MessageId>;

// Each input is a safe whole won value. A column total can exceed that range.
function totals<K extends string>(rows: ReadonlyArray<Record<NoInfer<K>, number>>, columns: Record<K, MessageId>) {
  return (Object.keys(columns) as K[]).map(key => ({
    key,
    label: t(columns[key]),
    value: fmtNumber(rows.reduce((total, row) => total + BigInt(row[key]), 0n)),
  }));
}

/** Only the selected file's own controls. The parser has already merged repeated employee rows. */
export function RegisterPreview({ rows }: { rows: readonly WageSource[] }) {
  const registers = rows.flatMap(row => row.payroll.expected_register ?? []);
  if (!registers.length) return <Banner tone="info">{t("payrollRun.source.noRegister")}</Banner>;
  if (registers.length !== rows.length) return (
    <Banner tone="warn">{t("payrollRun.source.missingRegister", { count: rows.length - registers.length })}</Banner>
  );

  const splits = registers.flatMap(row => row.deductions ?? []);
  return <>
    <Banner tone="info">{t("payrollRun.source.compareRegister", { count: rows.length })}</Banner>
    <KeyValue label={t("payrollRun.source.fileTotals")} density="dense" items={totals(registers, summary)} />
    {splits.length === rows.length ? (
      <details>
        <summary className={buttonClass("secondary")}>{t("payrollRun.source.splitTotals")}</summary>
        <KeyValue label={t("payrollRun.source.splitTotals")} density="dense" items={totals(splits, breakdown)} />
      </details>
    ) : (
      <Banner tone={splits.length ? "warn" : "info"}>
        {t("payrollRun.source.missingSplit", { count: rows.length - splits.length })}
      </Banner>
    )}
  </>;
}

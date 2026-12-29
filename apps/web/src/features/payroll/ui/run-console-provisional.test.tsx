// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtMinutes, fmtNumber } from "@console/i18n/format";
import type { PayrollLineSummary, PayrollRates, PayrollRunDetail } from "../domain/run-register";
import { RunRegisterTable } from "./run-console-columns";
import { RunPayslipPreview } from "./run-console-preview";

vi.mock("@tanstack/react-router", () => ({
  Link: ({ children }: { children: unknown }) => <span>{children as never}</span>,
  useRouter: () => undefined,
}));

beforeAll(() => loadCatalog("en"));

const line = (id: string, name: string, provisional: boolean) => ({
  id, employee_id: `e-${id}`, employee_display_name: name, employee_company: "Entity A",
  work_days: 22, overtime_hours: 0, leave_used: 0, gross_pay_source_present: true, net_pay_source_present: true,
  bank_account_registered: true, nts_tax_row_status: "VERIFIED_SOURCE_ROW", calculation_status: "READY_FOR_REVIEW", blockers: [],
  base_pay_won: 3_000_000, gross_won: 3_000_000, deductions: [], total_deductions_won: 0, net_won: 3_000_000,
  provisional, provisional_rate_codes: provisional ? ["LONG_TERM_CARE"] : [],
}) as unknown as PayrollLineSummary;

const detail: PayrollRunDetail = {
  run: {
    id: "00000000-0000-4000-8600-000000000011", legal_entity_id: "00000000-0000-4000-8100-000000000001",
    pay_group_id: "00000000-0000-4000-8500-000000000001", kind: "REGULAR", attribution_month: "2027-01",
    pay_date: "2027-02-25", period_start: "2027-01-01", period_end: "2027-01-31", variable_period_start: "2026-12-16",
    variable_period_end: "2027-01-15", source_label: "2027-01", status: "CALCULATED", calculation_enabled: true,
    created_at: "2027-02-10T09:00:00Z", updated_at: "2027-02-10T09:00:00Z",
  },
  legal_basis: {}, source_summary: {}, lines: [], lines_total: 2, lines_limit: 50, lines_offset: 0,
  exceptions_open: 0, exceptions_total: 0, missing_bank_account_count: 0, disbursement: null, payslip_delivery: null,
  calculation: { version: 1, calculated_at: "2027-02-10T09:00:00Z", calculated_lines: 2, blocked_lines: 0, payable: false, kernel_rate_table: "kr-2027", total_net_won: null },
};

test("a register row calculated on a provisional rate carries the provisional chip and its neighbour does not", () => {
  const html = renderToStaticMarkup(
    <RunRegisterTable
      lines={[line("l1", "Kim Alpha", true), line("l2", "Lee Beta", false)]}
      linesTotal={2}
      onSelect={() => {}}
      checkedIds={new Set()}
      onToggleRow={() => {}}
      onToggleAll={() => {}}
    />,
  );
  const rows = html.split("</tr>");
  expect(rows.find((row) => row.includes("Kim Alpha"))).toContain(t("payroll.run.provisionalBadge"));
  expect(rows.find((row) => row.includes("Lee Beta"))).not.toContain(t("payroll.run.provisionalBadge"));
});

test("a provisional line shows its provisional tag in the preview", () => {
  const html = renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <RunPayslipPreview detail={detail} line={line("l1", "Kim Alpha", true)} />
    </QueryClientProvider>,
  );
  expect(html).toContain(t("payroll.run.provisionalBadge"));
});

test("a line whose settlement refund outruns its deductions names that blocker in the preview", () => {
  const blocked = {
    ...line("l3", "Park Gamma", false), base_pay_won: null, gross_won: null, total_deductions_won: null, net_won: null,
    calculation_status: "READY_FOR_REVIEW", blockers: ["PROVISIONAL_SETTLEMENT_EXCEEDS_DEDUCTIONS"],
  } as unknown as PayrollLineSummary;
  const html = renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <RunPayslipPreview detail={detail} line={blocked} />
    </QueryClientProvider>,
  );
  expect(html).toContain(t("payroll.employee.settlementExceedsDeductions"));
  expect(html).not.toContain("PROVISIONAL_SETTLEMENT_EXCEEDS_DEDUCTIONS");
});

test("a line nobody has calculated yet says so, not the server's own sentences", () => {
  const sentences = [
    "Payroll calculation remains blocked until an official NTS row is attached",
    "HR must review source rows, leave balances, employment status, and statutory insurance applicability before approval",
    "Wage-statement issuance requires approved payroll run, passkey step-up, and immutable audit evidence",
  ];
  const waiting = {
    ...line("l9", "Yoo India", false), base_pay_won: null, gross_won: null, deductions: null, total_deductions_won: null, net_won: null,
    calculation_status: "BLOCKED_LEGAL_GATE", blockers: sentences,
  } as unknown as PayrollLineSummary;
  const html = renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <RunPayslipPreview detail={detail} line={waiting} />
    </QueryClientProvider>,
  );
  for (const sentence of sentences) expect(html).not.toContain(sentence);
  expect(html).toContain(t("payroll.employee.notComputed"));
});

test("a line left out for its pay source says what to fix and offers where to fix it", () => {
  for (const [code, label] of [
    ["NTS_WITHHOLDING_RETRO_SPANS_MONTHS", "payroll.employee.retroSpansMonths"],
    ["CONTRACT_TERMS_REQUIRES_PRORATION", "payroll.employee.contractProration"],
    ["REGISTER_MISMATCH", "payroll.employee.registerMismatch"],
    ["REGISTER_DEDUCTIONS_MISMATCH", "payroll.employee.registerDeductionsMismatch"],
    ["EARNING_ITEMS_INVALID", "payroll.employee.earningItemsInvalid"],
  ] as const) {
    const blocked = {
      ...line("l4", "Choi Delta", false), base_pay_won: null, gross_won: null, total_deductions_won: null, net_won: null,
      calculation_status: "BLOCKED_LEGAL_GATE", blockers: [code],
    } as unknown as PayrollLineSummary;
    const render = (onRecordPay?: () => void) => renderToStaticMarkup(
      <QueryClientProvider client={new QueryClient()}>
        <RunPayslipPreview detail={detail} line={blocked} onRecordPay={onRecordPay} />
      </QueryClientProvider>,
    );
    const html = render(() => undefined);
    expect(html).toContain(t(label));
    expect(html).not.toContain(code);
    expect(html).toContain(t("payroll.run.recordVerifiedPay"));
    // A reader who cannot calculate gets the reason without the action.
    expect(render()).not.toContain(t("payroll.run.recordVerifiedPay"));
  }
});

test("an approver reads every earning item, time taken off included, with its rate and time", () => {
  const terms = { rate_won: 15_000, supplement_won: 0, divisor: 1, units_micros: 160_000_000, factor_bps: 10_000 };
  const itemized = {
    ...line("l6", "Seo Foxtrot", false), base_pay_won: 2_396_250, overtime_pay_won: 236_842, overtime_minutes: 615,
    meal_allowance_won: 200_000, retro_adjustment_won: 5_000, gross_won: 2_838_092, net_won: 2_838_092,
    earning_items: [
      { bucket: "BASE", codes: ["hourly"], amount_won: 2_400_000, items: [{ ...terms, code: "hourly" }] },
      { bucket: "BASE", codes: ["late"], amount_won: -3_750, time_offset_for: "hourly",
        items: [{ ...terms, code: "late", units_micros: 15_000_000, units_divisor: 60 }] },
      { bucket: "PREMIUM", codes: ["extended", "night"], amount_won: 236_842, items: [
        { code: "extended", rate_won: 15_000, supplement_won: 209_000, divisor: 209, units_micros: 615_000_000, units_divisor: 60, factor_bps: 15_000 },
        { code: "night", rate_won: 0, supplement_won: 3_000_000, divisor: 209, units_micros: 1_500_000, factor_bps: 5_000 },
      ] },
      { bucket: "MEAL", codes: ["meal"], amount_won: 200_000, items: [{ ...terms, code: "meal", rate_won: 200_000, units_micros: 1_000_000 }] },
    ],
  } as unknown as PayrollLineSummary;
  const html = renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <RunPayslipPreview detail={detail} line={itemized} />
    </QueryClientProvider>,
  );
  const [earnings] = html.split("</table>");
  const rows = [...earnings!.matchAll(/<tr[^>]*>(.*?)<\/tr>/g)].map(([, row]) =>
    [...row!.matchAll(/<(?:th|td)[^>]*>(.*?)<\/(?:th|td)>/g)].map(([, cell]) => cell!.replace(/<[^>]+>/g, "")));
  const time = (minutes: number) => fmtMinutes(minutes);
  expect(rows).toEqual(expect.arrayContaining([
    [t("payslip.item.basePay"), "hourly 15,000 × 160", "2,400,000"],
    // The deduction names what it reduces, at the rate and for the time it was taken.
    [t("payslip.item.timeOffset"), `late → hourly 15,000 × ${time(15)}`, "-3,750"],
    // Items settled together share one amount; an unrounded hourly rate stays a fraction.
    [t("payslip.item.premium"), `extended (15,000 + 209,000 ÷ 209) × ${time(615)} × 1.5 · night 3,000,000 ÷ 209 × 1.5 × 0.5 · ${t("payroll.run.overtimeTimeDetail", { time: time(615), month: t("attendanceHolidays.monthN", { n: 1 }) })}`, "236,842"],
    [t("payslip.item.mealAllowance"), "meal", "200,000"],
    [t("payroll.run.retroAdjustment"), "", "5,000"],
  ]));
  // The items replace the bucket sums, so nothing is shown twice.
  expect(earnings).not.toContain("2,396,250");
});

test("an unreadable time cell is a note on a paid line, never a hold or a pay action", () => {
  const noted = { ...line("l5", "Han Echo", false), notices: ["SOURCE_TIME_UNREADABLE:regular_hours", "SOURCE_TIME_UNREADABLE:leave_used"] } as unknown as PayrollLineSummary;
  const html = renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <RunPayslipPreview detail={detail} line={noted} onRecordPay={() => undefined} />
    </QueryClientProvider>,
  );
  expect(html.split(t("payroll.employee.sourceTimeUnreadable")).length).toBe(2);
  expect(html).not.toContain("SOURCE_TIME_UNREADABLE");
  expect(html).not.toContain(t("payroll.run.recordVerifiedPay"));
  expect(html).toContain(fmtNumber(noted.net_won!));
});

test("the line preview states overtime in hours and minutes, never a rounded hour count", () => {
  const overtime = { ...line("l6", "Lee Foxtrot", false), overtime_pay_won: 100_000, overtime_hours: 1.33, overtime_minutes: 80 } as unknown as PayrollLineSummary;
  const shown = (over: object = {}) => renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <RunPayslipPreview detail={detail} line={{ ...overtime, ...over }} />
    </QueryClientProvider>,
  );
  const time = t("format.hoursMinutes", { hours: 1, minutes: 20 });
  expect(shown()).toContain(time);
  expect(shown()).not.toContain("1.33");
  // Other hours, and overtime without pay, have rows of their own, as on the payslip.
  const worked = { night_minutes: 60, holiday_minutes: 480 };
  const more = [t("payslip.item.nightTime", { time: fmtMinutes(60) }), t("payslip.item.holidayTime", { time: fmtMinutes(480) })];
  const rows = (figures: object) => [...shown(figures).split("</table>")[0]!.matchAll(/<tr[^>]*>(.*?)<\/tr>/g)].map(([, cells]) => cells!.replace(/(<[^>]+>)+/g, "|"));
  const alone = (words: string[]) => words.map(label => `|${label}|${t("payslip.item.noAmount")}|—|`);
  const paid = rows(worked);
  expect(paid).toEqual(expect.arrayContaining(alone(more)));
  expect(paid.filter(row => row.includes(t("payroll.run.overtimeTimeDetail", { time, month: t("attendanceHolidays.monthN", { n: 1 }) })))).toHaveLength(1);
  expect(paid.join()).not.toContain(t("payslip.item.overtimeTime", { time }) + "|");
  for (const [overtime_pay_won, gross_won] of [[null, 2_100_000], [0, 2_100_000], [0, 2_000_000]]) {
    const unpaid = rows({ ...worked, base_pay_won: 2_000_000, meal_allowance_won: 0, overtime_pay_won, gross_won });
    expect(unpaid).toEqual(expect.arrayContaining(alone([t("payslip.item.overtimeTime", { time }), ...more])));
    expect(unpaid.join()).not.toContain(t("payroll.run.col.overtimePay"));
  }
});

test("December's work paid in January shows December's premium rates and January's tax table", () => {
  const rate = {
    name: "Rate", basis: "MONTHLY_REMUNERATION", bearer: "EMPLOYEE_WHOLE", floor_won: null, cap_won: null, instrument_ko: "Statute", article_ko: "Art 1",
    promulgation_ko: "No 1", source_url: "https://example.com", provenance_ko: "Verified", retrieved_on: "2026-10-01",
  } as const;
  const of2026 = { ...rate, status: "ACTIVE", enforced_on: "2026-01-01", effective_from: "2026-01-01", effective_to_exclusive: "2027-01-01" } as const;
  const of2027 = { ...rate, status: "ACTIVE", enforced_on: "2027-01-01", effective_from: "2027-01-01", effective_to_exclusive: null } as const;
  const table = { code: "SIMPLIFIED_WITHHOLDING_TABLE", value: null, rate_num: null, rate_den: null, basis: "NOT_APPLICABLE", bearer: "NOT_APPLICABLE" } as const;
  const rates = (tables: PayrollRates["items"]): PayrollRates => ({ country_code: "KR", adopted: true, items: [
    { ...of2026, code: "NATIONAL_PENSION_EMPLOYEE", value: "475/10000", rate_num: 475, rate_den: 10_000 },
    { ...of2027, code: "NATIONAL_PENSION_EMPLOYEE", value: "500/10000", rate_num: 500, rate_den: 10_000 },
    { ...of2026, code: "EMPLOYMENT_INSURANCE_EMPLOYEE", value: "9/1000", rate_num: 9, rate_den: 1_000 },
    { ...of2027, code: "EMPLOYMENT_INSURANCE_EMPLOYEE", value: "10/1000", rate_num: 10, rate_den: 1_000 },
    ...tables,
  ] });
  const december = { ...detail, run: { ...detail.run, attribution_month: "2027-01", pay_date: "2027-01-10", period_start: "2026-12-01", period_end: "2026-12-31", variable_period_start: "2026-12-01", variable_period_end: "2026-12-31" } };
  const deductions = [{ code: "NATIONAL_PENSION", amount_won: 142_500 }, { code: "EMPLOYMENT_INSURANCE", amount_won: 27_000 }, { code: "INCOME_TAX", amount_won: 74_350 }];
  const paid = { ...line("l8", "Han Hotel", false), deductions, overtime_minutes: 90, overtime_pay_won: 20_000 } as unknown as PayrollLineSummary;
  const shown = (tables: PayrollRates["items"], line = paid) => renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <RunPayslipPreview detail={december} line={line} rates={rates(tables)} />
    </QueryClientProvider>,
  );
  const html = shown([{ ...of2026, ...table, status: "HELD" }, { ...of2027, ...table }]);
  expect(html).toContain(t("payroll.run.rateNote.rate", { rate: "4.75" }));
  expect(html).toContain(t("payroll.run.rateNote.rate", { rate: "0.9" }));
  expect(html).toContain(t("payroll.run.rateNote.simplifiedTax"));
  const worked = t("attendanceHolidays.monthN", { n: 12 });
  expect(html).toContain(t("payroll.run.overtimeTimeDetail", { time: fmtMinutes(90), month: worked }));
  // Where nothing is taken for the pension, the reason on file stands in place of the rate.
  const none = shown([], { ...paid, deductions: [{ code: "NATIONAL_PENSION", label_ko: "", source_url: "", amount_won: 0, none_because: "NEXT_MONTH" }] });
  expect(none).toContain(t("payrollRun.exceptions.pensionReason.NEXT_MONTH"));
  expect(none).not.toContain(t("payroll.run.rateNote.rate", { rate: "4.75" }));
  expect(none).not.toContain(t("payrollRun.pension.firstMonth"));
  // A table held back on the pay date explains no tax, whatever December's was.
  expect(shown([{ ...of2026, ...table }, { ...of2027, ...table, status: "HELD" }])).not.toContain(t("payroll.run.rateNote.simplifiedTax"));
});

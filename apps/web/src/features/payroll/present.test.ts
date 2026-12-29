// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { ApiError } from "@console/api";
import { isMessageId, loadCatalog, t, type MessageId } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { failureText } from "../../lib/refusal";
import { payrollErrorMessageKey } from "./domain/run-lifecycle";
import { payDateRule, payrollLifecycleError, periodRule, preflightLabel, preflightNote, rateValue, referenceStatus, refusedSource, standardHoursText, uncoveredSpan } from "./present";
import { rate } from "../../../../../e2e/mock/payroll";
beforeAll(() => loadCatalog("ko"));
test("typed pay rules render every explicit choice without inferred dates", () => {
  expect(payDateRule({ day: "LAST_DAY", month_offset: 1, non_business_day: "NEXT" })).toBe("다음 달 말일 · 휴일이면 다음 영업일");
  expect(payDateRule({ day: 25, month_offset: 0, non_business_day: "PREVIOUS" })).toBe("당월 25일 · 휴일이면 이전 영업일");
  expect(periodRule({ start_day: "FIRST", month_offset: -1 })).toBe("전월 1일부터 한 달");
  expect(periodRule({ start_day: 16, month_offset: 0 })).toBe("당월 16일부터 한 달");
});
for (const field of ["instrument_ko", "article_ko", "promulgation_ko", "enforced_on", "source_url", "retrieved_on", "provenance_ko"] as const) test(`missing ${field} hides the figure`, () => {
  expect(rateValue({ ...rate, [field]: "" })).toBe("근거 확인 필요");
});
test("unsafe source URLs hide the figure", () => {
  expect(rateValue({ ...rate, source_url: "javascript:alert(1)" })).toBe("근거 확인 필요");
});
test("cited rates show their supplied value", () => { expect(rateValue(rate)).toBe(rate.value); });
test("a contribution rate reads as a percent at its legal precision, never rounded", () => {
  const ratio = (num: number, den: number) => rateValue({ ...rate, value: `${num}/${den}`, rate_num: num, rate_den: den });
  expect(ratio(719, 10000)).toBe("7.19%");
  expect(ratio(9, 1000)).toBe("0.9%");
  expect(ratio(1314, 10000)).toBe("13.14%");
  expect(ratio(475, 10000)).toBe("4.75%");
  // A ratio with no finite decimal stays exact rather than rounded.
  expect(ratio(1, 3)).toBe("1/3");
});
test("no adopted pack never falls back to Korean rates", () => {
  expect(referenceStatus({ adopted: false, country_code: "US", items: [rate] })).toBe("기준표 없음");
});
test("held rates hide the figure even with a complete citation", () => {
  expect(rateValue({ ...rate, status: "HELD" })).toBe("근거 확인 필요");
});
test("unknown quantities remain held even with a complete active citation", () => {
  expect(rateValue({ ...rate, value: null })).toBe("근거 확인 필요");
});
test.each(["ko", "en"] as const)("every payroll lifecycle refusal and the provisional-rate refusal read from the %s catalog", async (locale) => {
  await loadCatalog(locale);
  for (const code of ["no_deliverable_payslips", "stale_version", "already_resolved", "approval_head_unresolved", "approval_delegation_sod_violation"]) {
    const key = payrollErrorMessageKey(code);
    expect(key, code).not.toBeNull();
    expect(isMessageId(key!), code).toBe(true);
    expect(payrollLifecycleError(code), code).toBe(t(key as MessageId));
  }
  const filing = new ApiError(409, "provisional_rates_unconfirmed", "rates for 2027 are not yet promulgated");
  expect(isMessageId("common.failed.code.provisional_rates_unconfirmed")).toBe(true);
  expect(failureText(filing)).toBe(t("common.failed.code.provisional_rates_unconfirmed" as MessageId));
});
test("a refused pay source names the employee and the item to correct", () => {
  const details = { employee_id: "e1", employee_display_name: "Kim Alpha", earning_code: "late" };
  const refusal = new ApiError(422, "payroll_time_rate_mismatch", "server text", [], undefined, true, [], { details });
  const text = failureText(refusal, payrollLifecycleError);
  expect(text).toBe(t("payrollRun.error.payroll_time_rate_mismatch"));
  expect(text).toMatch(/\p{Script=Hangul}/u);
  expect(refusedSource(refusal)).toBe("Kim Alpha · late");
  expect(refusedSource(new ApiError(422, "payroll_register_mismatch", "server text", [], undefined, true, [], { details: { employee_display_name: "Kim Alpha" } }))).toBe("Kim Alpha");
  expect(refusedSource(new ApiError(422, "validation_failed", "server text"))).toBe("");
  expect(refusedSource(new TypeError("network"))).toBe("");
});
test("an assessment month outside the qualified years is worded from its code", () => {
  const refusal = new ApiError(422, "employer_insurance_year_unsupported", "employer insurance schedule is qualified for 2026 and 2027 assessment months");
  const text = failureText(refusal, payrollLifecycleError);
  expect(text).toBe(t("payrollRun.error.employer_insurance_year_unsupported"));
  expect(text).toMatch(/\p{Script=Hangul}/u);
});

test("the minimum-wage hours name their source, and say so when the contract wage's stored hours differ by more than an hour", () => {
  const check = (hours: number | null, source?: "CONTRACT_WORKING_DAY" | "CONTRACT_WAGE") => ({ monthly_standard_hours: hours, monthly_standard_hours_source: source });
  expect(standardHoursText(check(174, "CONTRACT_WORKING_DAY"), 209)).toEqual({
    hours: t("payroll.employee.standardHours.workingDay", { hours: 174 }),
    differ: t("payroll.employee.standardHours.differ", { stored: 209, hours: 174 }),
  });
  // The figure and its source, with no aside on how it is rounded.
  expect(standardHoursText(check(174, "CONTRACT_WORKING_DAY"), 209)?.hours).not.toMatch(/[()]/);
  // Within an hour is the rounding of the same week, not a disagreement.
  expect(standardHoursText(check(209, "CONTRACT_WORKING_DAY"), 208)?.differ).toBeNull();
  expect(standardHoursText(check(209, "CONTRACT_WAGE"), 209)).toEqual({ hours: t("payroll.employee.standardHours.contractWage", { hours: 209 }), differ: null });
  // An older server names no source: it always used the contract wage.
  expect(standardHoursText(check(209), 209)?.hours).toBe(t("payroll.employee.standardHours.contractWage", { hours: 209 }));
  expect(standardHoursText(check(null), 209)).toBeNull();
});
test("close check notes read in words, and a note with no code stays unshown", () => {
  expect(preflightNote("snapshot_pending:2026-05,2026-06")).toBe(t("payrollRun.preflight.snapshotPending", { months: "2026-05, 2026-06" }));
  expect(preflightNote("pay_group_lock_at_close")).toBe(t("payrollRun.preflight.payGroupLock"));
  expect(preflightNote("unclosed_workplaces:2:2026-06")).toBe(t("payrollRun.preflight.unclosedWorkplaces", { count: 2, months: "2026-06" }));
  const span = t("payrollRun.preflight.periodRange", { from: fmtDate("2027-01-21"), to: fmtDate("2027-01-29") });
  expect(preflightNote("days_asked:2:7:2027-01-21:2027-01-29")).toBe(t("payrollRun.preflight.daysAsked", { count: 2, days: 7, span }));
  expect(preflightNote("days_to_come:1:1:2027-01-29:2027-01-29")).toBe(t("payrollRun.preflight.daysToCome", { count: 1, days: 1, span: fmtDate("2027-01-29") }));
  expect(preflightNote("days_in_monthly_pay:300:7:2027-01-21:2027-01-29")).toBe(t("payrollRun.preflight.daysInMonthlyPay", { count: 300, days: 7, span }));
  expect(preflightNote("wage_unit_missing:3:7:2027-01-21:2027-01-29")).toBe(t("payrollRun.preflight.wageUnitMissing", { count: 3, days: 7, span }));
  expect(preflightLabel({ key: "unrecorded_days", label_ko: "unrecorded_days" })).toBe(t("payrollRun.preflight.unrecordedDays"));
  expect(preflightLabel({ key: "pending_leave", label_ko: "As sent" })).toBe("As sent");
  expect(preflightNote(null)).toBeUndefined();
  expect(preflightNote("legacy free text")).toBeUndefined();
});
// A lock inside the attendance period leaves more than one run of days unlocked: each is named, and the one-press
// lock takes the first, whose lock the check then reads.
test("a close check names every run of unlocked days and offers the first to lock", () => {
  const range = (from: string, to: string) => t("payrollRun.preflight.periodRange", { from: fmtDate(from), to: fmtDate(to) });
  const one = "period_uncovered:2026-05-16:2026-05-31";
  const two = "period_uncovered:2026-05-16:2026-05-19:2026-05-26:2026-05-31";
  expect(preflightNote(one)).toBe(t("payrollRun.preflight.periodUncovered", { ranges: range("2026-05-16", "2026-05-31") }));
  expect(preflightNote(two)).toBe(
    t("payrollRun.preflight.periodUncovered", { ranges: `${range("2026-05-16", "2026-05-19")}, ${range("2026-05-26", "2026-05-31")}` }),
  );
  expect(uncoveredSpan(two)).toEqual({ start: "2026-05-16", end: "2026-05-19" });
});

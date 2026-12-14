// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { ApiError } from "@console/api";
import { failureText } from "../../lib/refusal";
import { payDateRule, payrollLifecycleError, periodRule, rateValue, referenceStatus } from "./present";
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
test("no adopted pack never falls back to Korean rates", () => {
  expect(referenceStatus({ adopted: false, country_code: "US", items: [rate] })).toBe("기준표 없음");
});
test("held rates hide the figure even with a complete citation", () => {
  expect(rateValue({ ...rate, status: "HELD" })).toBe("근거 확인 필요");
});
test("unknown quantities remain held even with a complete active citation", () => {
  expect(rateValue({ ...rate, value: null })).toBe("근거 확인 필요");
});
test("a year-split refusal is worded from its code, not the server's English", () => {
  const refusal = new ApiError(422, "assessment_year_split", "ASSESSMENT_YEAR_SPLIT: the base period ends 2026-12-31 but the attribution month is 2027-01.");
  const text = failureText(refusal, payrollLifecycleError);
  expect(text).toBe(t("payrollRun.error.assessment_year_split"));
  expect(text).toMatch(/\p{Script=Hangul}/u);
  expect(text).not.toContain("ASSESSMENT_YEAR_SPLIT");
});
test("an assessment month outside the qualified years is worded from its code", () => {
  const refusal = new ApiError(422, "employer_insurance_year_unsupported", "employer insurance schedule is qualified for 2026 and 2027 assessment months");
  const text = failureText(refusal, payrollLifecycleError);
  expect(text).toBe(t("payrollRun.error.employer_insurance_year_unsupported"));
  expect(text).toMatch(/\p{Script=Hangul}/u);
});

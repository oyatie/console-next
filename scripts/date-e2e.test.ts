// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, expect, test, vi } from "vitest";
import { fmtDate } from "@console/i18n/format";
import { koDay } from "../e2e/dates";
import { seededDateStyle } from "../e2e/experience";
import { koDate, kstDate } from "../e2e/flows";
import { statutoryRatesOn } from "../e2e/helpers/payroll";
import { koMonthDay, said } from "../e2e/sheet";

// The live journeys' pages seed no style, so they paint the shipped one.
const style = seededDateStyle(undefined);

test.each(["2026-10-26", "2027-10-12"])("E2E dates match the shared business date for %s", (day) => {
  expect(koDate(day)).toBe(day.replace(/-/g, ". ") + ".");
  expect(koMonthDay(day)).toBe(fmtDate(day, { style }));
  expect(koDay(day)).toBe(`${fmtDate(day, { style })} (${day === "2026-10-26" ? "월" : "화"})`);
});

test("date sentences escape regex punctuation and preserve the weekday", () => {
  // Sentences carry periods of their own ("… 처리합니다. 바로 반영됩니다"), whatever the date style.
  const sentence = said("전보 · {day} (예약). 바로 반영됩니다", "2026-10-26");
  const shown = `전보 · ${fmtDate("2026-10-26", { style })} (월) (예약). 바로 반영됩니다`;
  expect(shown).toMatch(sentence);
  expect(shown.replace(/[()]/g, "")).not.toMatch(sentence);
  expect(shown.replace(/\./g, "x")).not.toMatch(sentence);
  expect(shown.replace("(월)", "(화)")).not.toMatch(sentence);
});

afterEach(() => { vi.useRealTimers(); });

const DECEMBER = [
  ["MINIMUM_WAGE", "2026-01-01", "ACTIVE"], ["MINIMUM_WAGE", "2027-01-01", "SCHEDULED"],
  ["NATIONAL_PENSION_EMPLOYEE", "2026-01-01", "ACTIVE"], ["NATIONAL_PENSION_EMPLOYEE", "2027-01-01", "SCHEDULED"],
];
const JANUARY = [["MINIMUM_WAGE", "2027-01-01", "ACTIVE"], ["NATIONAL_PENSION_EMPLOYEE", "2027-01-01", "ACTIVE"]];

// The third run is New Year's morning in Korea, when UTC still says 31 December of the year before.
test.each([
  ["2026-12-29T03:00:00Z", "2026-12-29", "2027-03-29", "2028-03-28", DECEMBER],
  ["2026-12-31T03:00:00Z", "2026-12-31", "2027-03-31", "2028-03-30", DECEMBER],
  ["2026-12-31T23:30:00Z", "2027-01-01", "2027-04-01", "2028-03-31", JANUARY],
  ["2027-01-02T03:00:00Z", "2027-01-02", "2027-04-02", "2028-04-01", JANUARY],
])("a journey run at %s takes its dates and the rates in force from the Korean day %s", (at, today, in90, in455, rates) => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date(at) });
  expect([kstDate(), kstDate(90), kstDate(455)]).toEqual([today, in90, in455]);
  expect(statutoryRatesOn(kstDate()).map((rate) => [rate.code, rate.effective_from, rate.status])).toEqual(rates);
});

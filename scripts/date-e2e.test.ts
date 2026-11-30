// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { fmtDate } from "@console/i18n/format";
import { koDay } from "../e2e/dates";
import { seededDateStyle } from "../e2e/experience";
import { koDate } from "../e2e/flows";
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

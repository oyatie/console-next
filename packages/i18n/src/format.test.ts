import { afterEach, beforeAll, expect, test } from "vitest";
import { i18n, loadCatalog, t } from "./index";
import { fmtClock, fmtDate, fmtDayClock, fmtDateInput, fmtDateShortWeekday, fmtDateTime, fmtDateTimeShort, fmtKrw, fmtMinutes, fmtMonth, fmtNumber, fmtRecordTime, fmtWeekday, parseTimestamp } from "./format";

beforeAll(() => loadCatalog("ko"));
afterEach(() => i18n.set("ko"));

test.each(["ko", "en"] as const)("formats counts and decimals in %s without formatting a date first", locale => {
  i18n.set(locale);
  expect(fmtNumber(1234)).toBe("1,234");
  expect(fmtNumber(-1234.5)).toBe("-1,234.5");
});

test("parses RFC 3339 and rejects anything else", () => {
  expect(parseTimestamp("2026-09-30T05:45:53Z")?.toISOString()).toBe("2026-09-30T05:45:53.000Z");
  expect(parseTimestamp("nope")).toBeNull();
  expect(parseTimestamp(null)).toBeNull();
});

test("Korean dates and input use the app format with optional weekday", () => {
  expect(fmtDate("2026-09-30T20:00:00Z")).toBe("2026. 10. 01.");
  expect(fmtDate("2026-01-01")).toBe("2026. 01. 01.");
  expect(fmtDate("2026-10-20", { weekday: "short" })).toBe("2026. 10. 20. (화)");
  expect(fmtDate("2026-02-30")).toBe("—");
  expect(fmtDateInput("2026-10-20")).toBe("2026. 10. 20.");
  expect(fmtDateShortWeekday("2026-11-20")).toBe(`11-20 (${fmtWeekday("2026-11-20")})`);
  expect(fmtDateShortWeekday("")).toBe("");
  expect(fmtWeekday("2026-10-20")).toBe("화");
  expect(fmtMonth("2026-10")).toBe("2026년 10월");
});

test("a day in the years when Korea's clock stood half an hour back is still that day", () => {
  const tuesday = fmtDateShortWeekday("2026-10-20").slice(-4);
  expect(fmtDate("1957-02-26", { weekday: "short" })).toBe(`1957. 02. 26.${tuesday}`);
  expect(fmtDateShortWeekday("1957-02-26")).toBe(`02-26${tuesday}`);
  expect(fmtDate("1957-02-26", { style: "iso" })).toBe("1957-02-26");
  const days = [];
  for (let at = Date.UTC(1900, 0, 1); at < Date.UTC(2101, 0, 1); at += 86_400_000) days.push(new Date(at).toISOString().slice(0, 10));
  expect(days.filter(day => fmtDate(day, { style: "iso" }) !== day)).toEqual([]);
});

test("English dates and input follow the app language, not the browser language", () => {
  i18n.set("en");
  expect(fmtDate("2026-10-20")).toBe("10/20/2026");
  expect(fmtDate("2026-10-20", { weekday: "short" })).toBe("Tue, 10/20/2026");
  expect(fmtDateInput("2026-10-20")).toBe("10/20/2026");
  expect(fmtDateShortWeekday("2026-11-20")).toBe("Fri, 11/20");
  expect(fmtWeekday("2026-10-20")).toBe("Tue");
  expect(fmtMonth("2026-10")).toBe("October 2026");
});

test("the month-name style draws a business month without its year, and nothing for a month that is not one", () => {
  i18n.set("en");
  expect(fmtMonth("2026-10", "name")).toBe("October");
  expect(fmtMonth("2026-01", "name")).toBe("January");
  expect(fmtMonth("2026-13", "name")).toBe("—");
});

test("the ISO day style draws business dates as YYYY-MM-DD in Korean time, and a caller may pin the locale style", () => {
  const localeStyle = i18n.dateStyle;
  try {
    i18n.dateStyle = () => "iso";
    expect(fmtDate("2026-11-06")).toBe("2026-11-06");
    expect(fmtDate("2026-09-30T20:00:00Z")).toBe("2026-10-01");
    expect(fmtDate("2026-11-10", { weekday: "short" })).toBe(`2026-11-10 (${fmtWeekday("2026-11-10")})`);
    expect(fmtDate("2026-11-06", { style: "locale" })).toBe("2026. 11. 06.");
    expect(fmtDate("2026-02-30")).toBe("—");
    i18n.set("en");
    expect(fmtDate("2026-11-10", { weekday: "short" })).toBe("Tue, 2026-11-10");
    expect(fmtDate("2026-11-06", { style: "locale" })).toBe("11/06/2026");
  } finally {
    i18n.dateStyle = localeStyle;
  }
  expect(fmtDate("2026-11-06")).toBe("11/06/2026");
});

test("all timestamps use Korean business time, 24-hour time and a KST zone label", () => {
  expect(fmtDateTime("2026-09-30T05:45:53Z")).toBe("2026. 09. 30. 14:45 KST");
  expect(fmtDateTime("2026-10-02T07:40:00Z")).toBe("2026. 10. 02. 16:40 KST");
  expect(fmtDateTime(undefined)).toBe("—");
});

test("a record's time is today's clock time, or the date of a record from an earlier Korean day", () => {
  const now = new Date("2026-11-05T15:30:00Z"); // 00:30 on 6 November in Korea
  expect(fmtRecordTime("2026-11-05T15:10:00Z", now)).toBe(t("format.todayAt", { time: "00:10" }));
  expect(fmtRecordTime("2026-11-05T14:50:00Z", now)).toBe(fmtDate("2026-11-05"));
  expect(fmtRecordTime(undefined, now)).toBe("—");
});

test("a time beside its day is the bare Korean business clock", () => {
  expect(fmtClock("2026-10-02T07:40:00Z")).toBe("16:40");
  expect(fmtClock("not a time")).toBe("—");
  expect(fmtDayClock("2026-10-01T16:40:00Z")).toBe(`${fmtDate("2026-10-02")} 01:40`);
  expect(fmtDayClock(null)).toBe("—");
});

test("English timestamps keep the same KST instant and label", () => {
  i18n.set("en");
  expect(fmtDateTime("2026-09-30T05:45:53Z")).toBe("09/30/2026, 14:45 KST");
});

test("a duration in whole minutes reads as hours and minutes, never a decimal hour", async () => {
  await loadCatalog("en");
  i18n.set("en");
  expect([fmtMinutes(2200), fmtMinutes(2400), fmtMinutes(30), fmtMinutes(null)]).toEqual(["36 h 40 min", "40 h", "0 h 30 min", "Not computable"]);
});

test("missing money is 산정 불가, never 0", () => {
  expect(fmtKrw(null)).toBe("산정 불가");
  expect(fmtKrw("3000000")).toBe("3,000,000원");
});

test("money is shown as stored: a decimal string is never turned into a float first", () => {
  expect(fmtKrw("9007199254740993")).toContain("9,007,199,254,740,993");
  expect(fmtKrw("-1500")).toContain("-1,500");
});

test("the period-unlock formatter export remains compatible", () => {
  expect(fmtDateTimeShort).toBe(fmtDateTime);
  expect(fmtDateTimeShort("2026-10-02T07:40:00Z")).toBe("2026. 10. 02. 16:40 KST");
});

// SPDX-License-Identifier: LicenseRef-Proprietary
import { describe, expect, test } from "vitest";
import { attendanceRowTitles as titles, attendanceSheetWords as words } from "../../../../../../packages/i18n/src/catalogs/import-restricted-headers.json" with { type: "json" };
import { readPaste } from "./grid";

const daysOf = (month: string, length: number) => Array.from({ length }, (_, i) => `${month}-${String(i + 1).padStart(2, "0")}`);
const october = daysOf("2026-10", 31);
const sheet = (...lines: string[]) => lines.map((l) => l.split("|").join("\t")).join("\n");
/** Read with the rows of hours released and, where a sheet has clock times only, without. */
const read = (days: readonly string[], ...lines: string[]) => readPaste(sheet(...lines), ["20007", "20047"], days, { r: 0, c: 0 }, () => "WORK");
const clocks = (days: readonly string[], ...lines: string[]) => readPaste(sheet(...lines), ["20007", "20047"], days, { r: 0, c: 0 });
const values = (p: ReturnType<typeof read>) => Object.fromEntries(p.cells.map((x) => [`${x.r}/${x.date.slice(5)}`, x.value]));
const run = (from: number, to: number) => Array.from({ length: to - from + 1 }, (_, i) => String(from + i));
const row = (lead: string, cells: readonly string[]) => [lead, ...cells].join("|");
const fill = (n: number, value: string) => Array.from({ length: n }, () => value);
const BASIC = titles.basic[0]!;

describe("the days of a pasted sheet", () => {
  test("a second line of days starts a block with its own dates", () => {
    const lines = [row("employeeno|name|rowtype", run(1, 16)), row(`20007|Kim|${BASIC}`, fill(16, "8")), row("||", run(17, 31)), row(`20007|Kim|${BASIC}`, fill(15, "7")), row(`20047|Lee|${BASIC}`, ["", "6"])];
    const p = read(october, ...lines);
    expect(p.cells).toHaveLength(32);
    expect(values(p)).toMatchObject({ "0/10-01": "8h", "0/10-16": "8h", "0/10-17": "7h", "0/10-31": "7h", "1/10-18": "6h" });
    expect(p).toMatchObject({ refusal: null, left: [], missing: [] });
    // Someone who stands in the second half only does not land on the first.
    const times = clocks(october, row("employeeno|name", run(1, 16)), row("20007|Kim", ["9-18"]), row("|", run(17, 31)), row("20047|Lee", ["10-19"]));
    expect(values(times)).toEqual({ "0/10-01": "9-18", "1/10-17": "10-19" });
  });

  test("a second line of days is one whatever stands beside it, however long it is", () => {
    const [came, went, date] = [words.clockIn[0]!, words.clockOut[0]!, words.date[0]!], head = (days: readonly string[]) => row("employeeno|name|rowtype", days);
    const on20th = [...fill(4, ""), "8"], both = { "0/10-01": "8h", "0/10-20": "8h" };
    // 1 to 15 over 16 to 31: the 31st stands beside the heading.
    for (const lead of ["||", `||${date}`, `|${date}|`, `${date}||`, "|| ", "|Team B|"]) {
      const p = read(october, head(run(1, 15)), row(`20007|Kim|${BASIC}`, ["8"]), row(lead, run(16, 31)), row(`20007|Kim|${BASIC}`, [...on20th, ...fill(10, ""), "7"]));
      expect([values(p), p.titles, p.left], lead).toEqual([{ ...both, "0/10-31": "7h" }, [], []]);
      const times = clocks(october, head(run(1, 15)), row(`20007|Kim|${came}`, ["9"]), row(`||${went}`, ["18"]), row(lead, run(16, 31)), row(`20007|Kim|${came}`, ["", "10"]), row(`||${went}`, ["", "19"]));
      expect(values(times), lead).toEqual({ "0/10-01": "9-18", "0/10-17": "10-19" });
    }
    // The other way round, with the totals behind the last day of each line.
    const total = titles.total[0]!, moved = read(october, head([...run(1, 16), total]), row(`20007|Kim|${BASIC}`, ["8", ...fill(15, ""), "8"]), row(`||${date}`, [...run(17, 31), total]), row(`20007|Kim|${BASIC}`, [...fill(3, ""), "8", ...fill(11, ""), "8"]));
    expect([values(moved), moved.checks ?? []]).toEqual([both, []]);
    // Weekdays above the second line.
    const named = read(october, head(run(1, 15)), row(`20007|Kim|${BASIC}`, ["8"]), row("||", fill(16, "").map((_, i) => ["Fri", "Sat", "Sun", "Mon", "Tue", "Wed", "Thu"][i % 7]!)), row("||", run(16, 31)), row(`20007|Kim|${BASIC}`, on20th));
    expect([values(named), named.left]).toEqual([both, []]);
    // Working days only.
    const weeks = read(october, head(["1", "2", ...run(5, 9), ...run(12, 16)]), row(`20007|Kim|${BASIC}`, ["8"]), row(`||${date}`, [...run(19, 23), ...run(26, 30)]), row(`20007|Kim|${BASIC}`, ["", "8"]));
    expect(values(weeks)).toEqual(both);
    // A short last week with the word for it.
    expect(values(read(october, head(run(1, 4)), row(`20007|Kim|${BASIC}`, ["8"]), row(`||${date}`, ["19", "20"]), row(`20007|Kim|${BASIC}`, ["", "8"])))).toEqual(both);
  });

  test("hours that happen to count on stay hours, and a strange word beside them refuses the sheet", () => {
    const head = row("employeeno|name|rowtype", run(1, 15)), kim = row(`20007|Kim|${BASIC}`, fill(5, "8")), over = titles.overtime[0]!;
    for (const line of [`||${over}`, `20007|Kim|${over}`]) expect(values(read(october, head, kim, row(line, run(1, 5))))["0/10-05"], line).toBe("8h+5h");
    expect(read(october, head, kim, row("||extra", run(2, 6)))).toMatchObject({ cells: [], refusal: "uncertainDays", refusedDays: "2–6" });
    // Five evenings that each end an hour later.
    const times = clocks(october, head, row(`20007|Kim|${words.clockIn[0]}`, fill(5, "9")), row(`||${words.clockOut[0]}`, run(16, 20)));
    expect(values(times)).toMatchObject({ "0/10-01": "9-16", "0/10-05": "9-20" });
    // Totals and gaps make no line of days.
    expect(clocks(october, row("employeeno|name", ["1", "2", titles.total[0]!]), "20007|Kim|9-18||", "||1|2|3", "20047|Lee|9-18||").refusal).not.toBe("uncertainDays");
    expect(clocks(october, row("employeeno|name", run(1, 15)), "20007|Kim|9-18", "||1||2|3||4|||5", "20047|Lee|9-18").refusal).not.toBe("uncertainDays");
  });

  test("weekly blocks and a heading repeated on the next page keep their own days", () => {
    const head = (days: readonly string[]) => row("employeeno|name|rowtype", days);
    const p = read(october, head(run(1, 7)), row(`20007|Kim|${BASIC}`, ["8"]), "October 2|", head(run(8, 14)), row(`20007|Kim|${BASIC}`, ["7"]), head(run(8, 14)), row(`20047|Lee|${BASIC}`, ["6"]));
    expect(values(p)).toEqual({ "0/10-01": "8h", "0/10-08": "7h", "1/10-08": "6h" });
    expect(p.missing).toEqual([]);
    // The last week, without its other titles.
    expect(values(clocks(october, row("employeeno", ["1", "2"]), "20007|9-18|", "|30|31", "20007|10-19|"))).toEqual({ "0/10-01": "9-18", "0/10-30": "10-19" });
  });

  test("two lines of days above two rows for each person refuse the sheet", () => {
    const head = row("employeeno|name|rowtype", run(1, 15)), first = row(`20007|Kim|${BASIC}`, ["8", "8"]), weekdays = row("||", Array.from({ length: 15 }, (_, i) => ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][i % 7]!));
    const refused = { cells: [], refusal: "uncertainDays", refusedDays: "16–31" };
    for (const lines of [
      [head, row("||", run(16, 31)), first, row(`||${BASIC}`, ["7"])],
      [head, row("||", run(16, 31)), first, row(`20007|Kim|${BASIC}`, ["7"])],
      [head, row("||", run(16, 31)), first],
      [head, weekdays, row("||", run(16, 31)), first],
      [head, "||", row("||", run(16, 31)), first],
      [head, row("employeeno|name|rowtype", run(16, 31)), first],
    ]) expect(read(october, ...lines), lines[1]).toMatchObject(refused);
    // The same days once more are the same days.
    expect(values(read(october, head, row("||", run(1, 15)), first))).toEqual({ "0/10-01": "8h", "0/10-02": "8h" });
  });

  test("days that go back to ones no block had refuse the sheet, unless each says which day it is", () => {
    const head = (days: readonly string[]) => row("employeeno|name|rowtype", days), kim = row(`20007|Kim|${BASIC}`, ["8"]), lee = row(`20047|Lee|${BASIC}`, ["6"]);
    for (const second of [row("||", run(1, 20)), head(run(1, 20))]) expect(read(october, head(run(21, 30)), kim, second, kim), second).toMatchObject({ cells: [], refusal: "uncertainDays", refusedDays: "1–20" });
    const written = read(october, head(["9/21", ...run(22, 30)]), kim, head(["10/1", ...run(2, 20)]), kim);
    expect([values(written), written.outside]).toEqual([{ "0/10-01": "8h" }, ["2026-09-21"]]);
    expect(values(read(october, head(["21(Wed)", "22"]), kim, head(["1(Thu)", "2"]), kim))).toEqual({ "0/10-21": "8h", "0/10-01": "8h" });
    // The next person's page starts again.
    const pages = [run(1, 15), run(16, 31)];
    expect(values(read(october, ...[kim, lee].flatMap((who) => pages.flatMap((days) => [head(days), who]))))).toEqual({ "0/10-01": "8h", "0/10-16": "8h", "1/10-01": "6h", "1/10-16": "6h" });
  });

  test("a short line of days beside a strange word refuses the sheet", () => {
    const head = row("employeeno|name|rowtype", run(1, 10)), kim = row(`20007|Kim|${BASIC}`, ["8"]);
    for (const line of [row("|Team B|", run(11, 14)), "|Team B||31"]) expect(read(october, head, kim, line, kim), line).toMatchObject({ cells: [], refusal: "uncertainDays" });
    // Evenings under a title nobody knows: five of them count on, among others.
    const evenings = clocks(october, head, row(`20007|Kim|${words.clockIn[0]}`, fill(8, "9")), row("||extra", ["18", "16", "17", "18", "19", "20", "18", "18"]));
    expect(evenings).toMatchObject({ cells: [], refusal: "uncertainDays" });
    // Two hours or a sum of minutes under one are asked about.
    expect(read(october, head, kim, "||extra|2|3").refusal).not.toBe("uncertainDays");
    expect(read(october, head, kim, "||extra|40").refusal).not.toBe("uncertainDays");
  });

  test("a row that may be days or hours refuses the sheet instead of moving the rows below it", () => {
    const p = clocks(october, "employeeno|name|1|2|3", "20007|Kim|9-18||", "||8|9|", "20047|Lee|9-18||");
    expect(p).toMatchObject({ cells: [], refusal: "uncertainDays", refusedDays: "8–9" });
    // Decimals and numbers that do not count on are no days.
    for (const hours of ["||1.5|2.5|", "||8|8|", "||9|8|", "|Lee|4|5|"]) expect(clocks(october, "employeeno|name|1|2|3", "20007|Kim|9-18||", hours).refusal, hours).not.toBe("uncertainDays");
  });

  test("a pay period from the 21st takes the days of the open month and names the others", () => {
    const period = [...run(21, 30), ...run(1, 20)];
    for (const p of [read(october, row("employeeno|name|rowtype", period), row(`20007|Kim|${BASIC}`, fill(30, "8"))), clocks(october, row("employeeno|name", period), row("20007|Kim", fill(30, "9-18")))]) {
      expect(p.cells.map((x) => x.date)).toEqual(october.slice(0, 20));
      expect(p.outside).toEqual(run(21, 30).map((d) => `2026-09-${d}`));
    }
    // Opened as September it is the other half, and the months may be written in the heading.
    expect(clocks(daysOf("2026-09", 30), row("employeeno|name", period), row("20007|Kim", fill(30, "9-18"))).cells.map((x) => x.date.slice(5))).toEqual(run(21, 30).map((d) => `09-${d}`));
    const written = clocks(october, row("employeeno|name", ["9/29", "30", "10/1", "2(Fri)"]), row("20007|Kim", fill(4, "9-18")));
    expect([values(written), written.outside]).toEqual([{ "0/10-01": "9-18", "0/10-02": "9-18" }, ["2026-09-29", "2026-09-30"]]);
  });

  test("a run past the end of a month is read only where one month fits", () => {
    // January: both December and January have 31 days.
    const january = daysOf("2027-01", 31), period = [...run(21, 31), ...run(1, 20)], line = row("20007|Kim", fill(31, "9-18"));
    expect(clocks(january, row("employeeno|name", period), line)).toMatchObject({ cells: [], refusal: "uncertainDays", refusedDays: "21–20" });
    // Weekdays settle it: 21 December 2026 is a Monday.
    const names = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    const dated = clocks(january, row("employeeno|name", period), row("|", period.map((_, i) => names[i % 7]!)), line);
    expect([dated.cells.length, dated.outside!.length, dated.cells[0]!.date]).toEqual([20, 11, "2027-01-01"]);
    // A template that keeps its empty 31st: September or October cannot be told.
    expect(clocks(october, row("employeeno|name", period), row("20007|Kim", [...fill(10, "9-18"), "", ...fill(20, "9-18")])).refusal).toBe("uncertainDays");
    // Days out of order in one month are no run.
    expect(values(clocks(october, "employeeno|15|1|3", "20007|12-20|9-18|10-19"))).toEqual({ "0/10-15": "12-20", "0/10-01": "9-18", "0/10-03": "10-19" });
  });

  test("weekdays that do not fit the open month say it is another one", () => {
    for (const lines of [["employeeno|1(Tue)|2(Wed)", "20007|9-18|"], ["employeeno|1|2", "|Tue|Wed", "20007|9-18|"]]) expect(clocks(october, ...lines)).toMatchObject({ cells: [], refusal: "wrongMonth" });
    expect(clocks(october, "employeeno|10/1(Tue)", "20007|9-18").refusal).toBe("uncertainDays");
  });

  test("a day the month does not have is passed over while it is empty", () => {
    const november = daysOf("2026-11", 30), head = row("employeeno", run(1, 31));
    expect(clocks(november, head, row("20007", ["9-18"])).cells).toHaveLength(1);
    expect(clocks(november, head, row("20007", fill(31, "9-18"))).refusal).toBe("dayOutsideMonth");
  });

  test("a second person without a number in a sheet of clock times is not the one above", () => {
    const head = "employeeno|name|rowtype|1|2", [came, went] = [words.clockIn[0]!, words.clockOut[0]!];
    const pair = (who: string, from: string, to: string) => [`${who}|${came}|${from}`, `||${went}|${to}`];
    expect(values(clocks(october, head, ...pair("20007|Kim", "9|", "18|")))).toEqual({ "0/10-01": "9-18" });
    for (const who of ["|Kim", "|", "|Lee"]) expect(clocks(october, head, ...pair("20007|Kim", "9|", "18|"), ...pair(who, "|10", "|19")).refusal, who).toBe("employeeNumberRequired");
    expect(clocks(october, "employeeno|name|1|2", "20007|Kim|9-18|", "|Lee||9-18").refusal).toBe("employeeNumberRequired");
  });
});

// SPDX-License-Identifier: LicenseRef-Proprietary
import { describe, expect, test } from "vitest";
import entryWords from "../../../../../../backend/crates/attendance/domain/data/entry-words.json" with { type: "json" };
import { attendanceRowTitles as titles } from "../../../../../../packages/i18n/src/catalogs/import-restricted-headers.json" with { type: "json" };
import { draftState, readPaste } from "./grid";

const october = Array.from({ length: 31 }, (_, i) => `2026-10-${String(i + 1).padStart(2, "0")}`);
const [BASIC, OVER, NIGHT, HOLIDAY, HOLIDAY_OVER, TOTAL] = [titles.basic[0]!, titles.overtime[0]!, titles.night[0]!, titles.holiday[0]!, titles.holidayOvertime[0]!, titles.total[0]!];
const [HOL, NGT, LEAVE] = [entryWords.words.holiday.at(-1)!, entryWords.words.night[0]!, entryWords.words.leave[2]!];
// 1 and 2 October 2026 are work days here, 3 a rest day, 4 a weekly holiday.
const kinds: Record<string, string> = { "2026-10-03": "REST_DAY", "2026-10-04": "WEEKLY_HOLIDAY" };
const planKind = (_: number, date: string) => kinds[date] ?? "WORK";
const sheet = (...lines: string[]) => lines.map((l) => l.split("|").join("\t")).join("\n");
const read = (...lines: string[]) => readPaste(sheet(...lines), ["20007", "20047"], october, { r: 0, c: 9 }, planKind);
/** The values by day and person: "0/1" is the first person's first day. */
const values = (p: ReturnType<typeof read>) => Object.fromEntries(p.cells.map((x) => [`${x.r}/${Number(x.date.slice(8))}`, x.value]));
const HEAD = "employeeno|name|rowtype|1|2|3|4";

describe("a month sheet with rows of hours per person", () => {
  test("basic, overtime, night and holiday rows make one value a day, all of them readable", () => {
    const p = read(
      `${HEAD}|sum`,
      `20007|Kim|${BASIC}|8|8|||16`,
      `||${OVER}|2|0|4||6`,
      `||${NIGHT}|3|-|||3`,
      `||${HOLIDAY}||||8|8`,
      `20047|Lee|${BASIC}|8.5|7:30|||16`,
      `||${OVER}|0.5||||0.5`,
      `||${NIGHT}|||||`,
      `||${HOLIDAY}||||10|10`,
    );
    expect(values(p)).toEqual({
      "0/1": `8h+2h ${NGT} 3h`, "0/2": "8h", "0/3": "0h+4h", "0/4": `8h ${HOL}`,
      "1/1": "8h30m+30m", "1/2": "7h30m", "1/4": `10h ${HOL}`,
    });
    expect(p.cells.every((x) => draftState({ value: x.value, base: null }, planKind(x.r, x.date), true).ok)).toBe(true);
    expect(p).toMatchObject({ refusal: null, matched: 2, missing: [], left: [], ignoredColumns: ["sum"], ignoredRows: [] });
  });

  test("the row titles are found where their column has no title of its own", () => {
    const p = read("employeeno|name||1|2", `20007|Kim|${BASIC}|8|8`, `||${OVER}|2|`);
    expect(values(p)).toEqual({ "0/1": "8h+2h", "0/2": "8h" });
  });

  test("a sheet of extra hours only adds to the schedule on a work day and is all there is on a day off", () => {
    const p = read(HEAD, `20007|Kim|${OVER}|2|3|4|`, `||${NIGHT}|1|||`, `||${HOLIDAY}||||8`);
    expect(values(p)).toEqual({ "0/1": `+2h ${NGT} 1h`, "0/2": "+3h", "0/3": "0h+4h", "0/4": `8h ${HOL}` });
    expect(p.left).toEqual([]);
  });

  test("extra hours are added to the schedule only where the sheet leaves no doubt", () => {
    // With basic rows, a day that has none is a day of overtime only.
    expect(values(read(HEAD, `20007|Kim|${BASIC}||8|`, `||${OVER}|4||`))["0/1"]).toBe("0h+4h");
    // A row nobody can read may say that the day was not as scheduled.
    const late = read(HEAD, `20007|Kim|${OVER}|2|2|`, "||late|1:00||");
    expect(late.left!.map((x) => [x.date.slice(8), x.why])).toEqual([["01", "rowTitle"], ["01", "noBasicHours"]]);
    expect(values(late)["0/2"]).toBe("+2h");
    // A code beside hours is no plain day off: neither is dropped.
    expect(read(HEAD, `20007|Kim|${BASIC}|${LEAVE}||`, `||${OVER}|2||`).left).toEqual([{ number: "20007", name: "Kim", date: "2026-10-01", words: `${BASIC}: ${LEAVE} · ${OVER}: 2`, why: "entry_unreadable" }]);
  });

  test("extra hours on a day without a schedule are not guessed", () => {
    const p = readPaste(sheet(HEAD, `20007|Kim|${OVER}|2`), ["20007"], october, { r: 0, c: 0 }, () => "NO_SCHEDULE");
    expect(p.left).toEqual([{ number: "20007", name: "Kim", date: "2026-10-01", words: `${OVER}: 2`, why: "noBasicHours" }]);
  });

  test("holiday hours within eight and beyond are the holiday work of the day", () => {
    const beyond = titles.holidayOvertime.find((x) => x.includes("8"))!;
    for (const second of [HOLIDAY_OVER, beyond.replace("8", "(8") + ")"]) expect(values(read(HEAD, `20007|Kim|${HOLIDAY}||||8`, `||${second}||||2`))).toEqual({ "0/4": `10h ${HOL}` });
  });

  test("a day the rows do not settle is named with its reason and never stops the others", () => {
    const p = read(
      HEAD,
      `20007|Kim|${BASIC}|8|8||8`,
      `||${OVER}||x||`,
      `||${NIGHT}|9||2|`,
      `||${HOLIDAY}||||8`,
      `20047|Lee|${BASIC}|8|${LEAVE}||`,
      `||${OVER}|1|||`,
    );
    expect(p.left).toEqual([
      { number: "20007", name: "Kim", date: "2026-10-01", words: `${BASIC}: 8 · ${NIGHT}: 9`, why: "night_exceeds_hours" },
      { number: "20007", name: "Kim", date: "2026-10-02", words: `${BASIC}: 8 · ${OVER}: x`, why: "entry_unreadable" },
      { number: "20007", name: "Kim", date: "2026-10-04", words: `${BASIC}: 8 · ${HOLIDAY}: 8`, why: "rowsClash" },
      { number: "20007", name: "Kim", date: "2026-10-03", words: `${NIGHT}: 2`, why: "noBasicHours" },
      { number: "20047", name: "Lee", date: "2026-10-02", words: `${BASIC}: ${LEAVE}`, why: "leave_not_stored" },
    ]);
    expect(values(p)["1/1"]).toBe("8h+1h");
    // Each stays in the grid as a refused draft, so nothing of it is saved until someone types the day.
    for (const x of p.left!) {
      const cell = p.cells.find((c) => c.date === x.date && c.r === (x.number === "20007" ? 0 : 1))!;
      for (const kind of ["WORK", "REST_DAY", "WEEKLY_HOLIDAY", "NO_SCHEDULE", undefined]) expect(draftState({ value: cell.value, base: null }, kind, true).ok, cell.value).toBe(false);
    }
  });

  test("a row nobody here can read is listed by person while the rows beside it go in", () => {
    const p = read(HEAD, `20007|Kim|${BASIC}|8|8||`, "||late|0:30|0||");
    expect(values(p)).toEqual({ "0/1": "8h", "0/2": "8h" });
    expect(p.left).toEqual([{ number: "20007", name: "Kim", date: "2026-10-01", words: "late: 0:30", why: "rowTitle" }]);
  });

  test("total rows are left out and named, and never land on the last person", () => {
    const p = read(HEAD, `20007|Kim|${BASIC}|8|8||`, `||${TOTAL}|8|8||`, `|${TOTAL}|${BASIC}|80|80||`, `||${OVER}|9|9||`);
    expect(values(p)).toEqual({ "0/1": "8h", "0/2": "8h" });
    expect(p).toMatchObject({ ignoredRows: [TOTAL], left: [], missing: [] });
  });

  test("people who are not on the sheet here and rows without a number are named", () => {
    const p = read(HEAD, `20007|Kim|${BASIC}|8|||`, `99999|Park|${BASIC}|8|||`, `|Choi|${BASIC}|8|||`, `||${OVER}|1|||`);
    expect(values(p)).toEqual({ "0/1": "8h" });
    expect(p.missing).toEqual(["99999 Park"]);
    expect(p.left).toEqual([{ number: "", name: "Choi", date: "2026-10-01", words: `${BASIC}: 8 · ${OVER}: 1`, why: "employeeNumberRequired" }]);
  });

  test("rows above the first person are titles, unless they hold hours", () => {
    const p = read(HEAD, "|||Thu|Fri|Sat|Sun", `||${OVER}|2|||`, `20007|Kim|${BASIC}|8|||`);
    expect(values(p)).toEqual({ "0/1": "8h" });
    expect(p.left).toEqual([{ number: "", name: "", date: "2026-10-01", words: `${OVER}: 2`, why: "employeeNumberRequired" }]);
  });

  test("two rows of one kind for a day are not added up", () => {
    const p = read(HEAD, `20007|Kim|${OVER}|2|1||`, `20007|Kim|${OVER}|2|||`);
    expect(p.left!.map((x) => x.why)).toEqual(["rowsClash"]);
    expect(values(p)["0/2"]).toBe("+1h");
  });

  test("hours written as parts of a day are not taken for hours", () => {
    const p = read(HEAD, `20007|Kim|${BASIC}|0.333333|0.5||`);
    expect(p.left!.map((x) => x.why)).toEqual(["excel_fraction", "excel_fraction"]);
  });

  test("before hours are released such a sheet is refused as before", () => {
    const text = sheet(HEAD, `20007|Kim|${BASIC}|8|||`);
    expect(readPaste(text, ["20007"], october, { r: 0, c: 0 }).refusal).toBe("unsupportedRowType");
    expect(readPaste(text.replace(BASIC, "late"), ["20007"], october, { r: 0, c: 0 }, planKind).refusal).toBe("unknownRowTitle");
  });
});

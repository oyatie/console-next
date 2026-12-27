// SPDX-License-Identifier: LicenseRef-Proprietary
import { describe, expect, test } from "vitest";
import entryWords from "../../../../../../backend/crates/attendance/domain/data/entry-words.json" with { type: "json" };
import { attendanceRowTitles as titles } from "../../../../../../packages/i18n/src/catalogs/import-restricted-headers.json" with { type: "json" };
import { draftState, readPaste } from "./grid";
import type { TitleAnswers } from "./paste-titles";

const october = Array.from({ length: 31 }, (_, i) => `2026-10-${String(i + 1).padStart(2, "0")}`);
const [BASIC, OVER, NIGHT, HOLIDAY, HOLIDAY_OVER, TOTAL] = [titles.basic[0]!, titles.overtime[0]!, titles.night[0]!, titles.holiday[0]!, titles.holidayOvertime[0]!, titles.total[0]!];
const [HOL, NGT, LEAVE] = [entryWords.words.holiday.at(-1)!, entryWords.words.night[0]!, entryWords.words.leave[2]!];
// 1 and 2 October 2026 are work days here, 3 a rest day, 4 a weekly holiday.
const kinds: Record<string, string> = { "2026-10-03": "REST_DAY", "2026-10-04": "WEEKLY_HOLIDAY" };
const planKind = (_: number, date: string) => kinds[date] ?? "WORK";
const sheet = (...lines: string[]) => lines.map((l) => l.split("|").join("\t")).join("\n");
const told = (answers: TitleAnswers, ...lines: string[]) => readPaste(sheet(...lines), ["20007", "20047"], october, { r: 0, c: 9 }, planKind, answers);
const read = (...lines: string[]) => told({}, ...lines);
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
    // With basic rows, overtime alone is all there is on a day off, but would make a planned day a day away.
    const alone = read(HEAD, `20007|Kim|${BASIC}|0|8||`, `||${OVER}|4||4|`);
    expect(values(alone)).toEqual({ "0/1": `${OVER}: 4`, "0/2": "8h", "0/3": "0h+4h" });
    expect(alone.left).toEqual([{ r: 0, number: "20007", name: "Kim", date: "2026-10-01", words: `${OVER}: 4`, why: "noBasicHours" }]);
    // A row that is not entered may say that the day was not as scheduled.
    const late = told({ late: "none" }, HEAD, `20007|Kim|${OVER}|2|2|`, "||late|1:00||");
    expect(late.left!.map((x) => [x.date.slice(8), x.why])).toEqual([["01", "noBasicHours"]]);
    expect(values(late)["0/2"]).toBe("+2h");
    // A code beside hours is no plain day off: neither is dropped.
    expect(read(HEAD, `20007|Kim|${BASIC}|${LEAVE}||`, `||${OVER}|2||`).left).toEqual([{ r: 0, number: "20007", name: "Kim", date: "2026-10-01", words: `${BASIC}: ${LEAVE} · ${OVER}: 2`, why: "entry_unreadable" }]);
  });

  test("extra hours on a day without a schedule are not guessed", () => {
    const p = readPaste(sheet(HEAD, `20007|Kim|${OVER}|2`), ["20007"], october, { r: 0, c: 0 }, () => "NO_SCHEDULE");
    expect(p.left).toEqual([{ r: 0, number: "20007", name: "Kim", date: "2026-10-01", words: `${OVER}: 2`, why: "noBasicHours" }]);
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
      { r: 0, number: "20007", name: "Kim", date: "2026-10-01", words: `${BASIC}: 8 · ${NIGHT}: 9`, why: "night_exceeds_hours" },
      { r: 0, number: "20007", name: "Kim", date: "2026-10-02", words: `${BASIC}: 8 · ${OVER}: x`, why: "entry_unreadable" },
      { r: 0, number: "20007", name: "Kim", date: "2026-10-04", words: `${BASIC}: 8 · ${HOLIDAY}: 8`, why: "rowsClash" },
      { r: 0, number: "20007", name: "Kim", date: "2026-10-03", words: `${NIGHT}: 2`, why: "noBasicHours" },
      { r: 1, number: "20047", name: "Lee", date: "2026-10-02", words: `${BASIC}: ${LEAVE}`, why: "leave_not_stored" },
    ]);
    expect(values(p)["1/1"]).toBe("8h+1h");
    // Each stays in the grid as a refused draft, so nothing of it is saved until someone types the day.
    for (const x of p.left!) {
      const cell = p.cells.find((c) => c.date === x.date && c.r === (x.number === "20007" ? 0 : 1))!;
      for (const kind of ["WORK", "REST_DAY", "WEEKLY_HOLIDAY", "NO_SCHEDULE", undefined]) expect(draftState({ value: cell.value, base: null }, kind, true).ok, cell.value).toBe(false);
    }
  });

  test("a title nobody here knows is asked about once, and nothing is read before the answer", () => {
    const lines = [HEAD, `20007|Kim|${BASIC}|8|8||`, `||${OVER}(min)|10||90|`, `20047|Lee|${BASIC}|8|||`, `||${OVER}(MIN)|20|||`];
    const p = read(...lines), key = `${OVER}(min)`;
    expect(p).toMatchObject({ cells: [], refusal: null, titles: [{ key, title: key, samples: ["10", "90", "20"], reading: null }] });
    expect(p.titles![0]!.options).toEqual(expect.arrayContaining(["overtime", "overtime/m", "none"]));
    expect(values(told({ [key]: "overtime/m" }, ...lines))).toEqual({ "0/1": "8h+10m", "0/2": "8h", "0/3": "0h+1h30m", "1/1": "8h+20m" });
    expect(values(told({ [key]: "overtime" }, ...lines))["0/1"]).toBe("8h+10h");
    // The answer stays beside what was read with it.
    expect(told({ [key]: "overtime/m" }, ...lines).titles).toMatchObject([{ key, reading: "overtime/m" }]);
    const left = told({ [key]: "none" }, ...lines);
    expect([values(left), left.ignoredRows, left.left]).toEqual([{ "0/1": "8h", "0/2": "8h", "1/1": "8h" }, [`${OVER}(min)`, `${OVER}(MIN)`], []]);
    // An answer the title no longer offers asks again.
    expect(told({ [key]: "overtime/m" }, HEAD, `20007|Kim|${OVER}(min)|0:10|||`).titles![0]!.reading).toBeNull();
  });

  test("a title is never shortened to a word inside it", () => {
    for (const title of [`${OVER}(${NIGHT})`, `${HOLIDAY}${NIGHT}`, `${NIGHT}(x)`, `${TOTAL}(x)`]) {
      const p = read(HEAD, `20007|Kim|${BASIC}|8|||`, `||${title}|3|||`);
      expect([p.cells, p.titles!.map((x) => x.title)], title).toEqual([[], [title]]);
    }
    // Hours of their own that lie at night, and a night share of the hours above, are different answers.
    const lines = [HEAD, `20007|Kim|${BASIC}|8|||`, `||${OVER}(${NIGHT})|3|||`], key = `${OVER}(${NIGHT})`;
    expect(values(told({ [key]: "overtimeNight" }, ...lines))["0/1"]).toBe(`8h+3h ${NGT} 3h`);
    expect(values(told({ [key]: "night" }, ...lines))["0/1"]).toBe(`8h ${NGT} 3h`);
    expect(values(told({ x: "holidayNight" }, HEAD, `20007|Kim|${HOLIDAY}||||6`, "||x||||2"))["0/4"]).toBe(`8h ${HOL} ${NGT} 2h`);
  });

  test("plain numbers that cannot be hours leave the unit of every row open", () => {
    const lines = [HEAD, `20007|Kim|${BASIC}|480|480||`, `||${OVER}|15||15|`, `||${NIGHT}|1:30|||`];
    const p = read(...lines);
    expect([p.cells, p.titles!.map((x) => [x.key, x.options])]).toEqual([[], [[BASIC, ["basic", "basic/m"]], [OVER, ["overtime", "overtime/m"]]]]);
    expect(values(told({ [BASIC]: "basic/m", [OVER]: "overtime/m" }, ...lines))).toEqual({ "0/1": `8h+15m ${NGT} 1h30m`, "0/2": "8h", "0/3": "0h+15m" });
    // Fifteen hours of overtime alone are possible, but not certain.
    const alone = [HEAD, `20007|Kim|${OVER}|||15|`];
    expect(read(...alone).titles!.map((x) => x.key)).toEqual([OVER]);
    expect(values(told({ [OVER]: "overtime" }, ...alone))).toEqual({ "0/3": "0h+15h" });
    expect(read(HEAD, `20007|Kim|${BASIC}|24|||`).titles).toEqual([]);
  });

  test("a row without a title is listed by person while the rows beside it go in", () => {
    const p = read(HEAD, `20007|Kim|${BASIC}|8|8||`, "|||0:30|0||");
    expect(values(p)).toEqual({ "0/1": "8h", "0/2": "8h" });
    expect(p.left).toEqual([{ r: 0, number: "20007", name: "Kim", date: "2026-10-01", words: "0:30", why: "rowTitle" }]);
  });

  test("total rows are left out and named, and never land on the last person", () => {
    const p = read(HEAD, `20007|Kim|${BASIC}|8|8||`, `||${TOTAL}|8|8||`, `|${TOTAL}|${BASIC}|80|80||`, `||${OVER}|90|90||`);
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

  test("a person who comes again without a number is somebody the sheet does not name", () => {
    for (const again of [`|Kim|${BASIC}||7||`, `||${BASIC}||7||`]) {
      const p = read(HEAD, `20007|Kim|${BASIC}|8|||`, `||${OVER}|1|||`, again, `||${OVER}|1|2||`);
      expect(values(p)).toEqual({ "0/1": "8h+1h" });
      expect(p.left!.map((x) => [x.number, x.date.slice(8), x.words, x.why])).toEqual([["", "02", `${BASIC}: 7 · ${OVER}: 2`, "employeeNumberRequired"], ["", "01", `${OVER}: 1`, "employeeNumberRequired"]]);
    }
  });

  test("the sheet's totals are compared with what was read, and only a difference is named", () => {
    // Overtime that basic already holds, night hours that basic leaves out, and a day that has nothing but a total.
    const p = read(HEAD, `20007|Kim|${BASIC}|10|4|8|`, `||${OVER}|2|||`, `||${NIGHT}||4||`, `||${TOTAL}|10|8|8|8`);
    expect(p.checks).toEqual([
      { number: "20007", name: "Kim", at: { date: "2026-10-01" }, sheet: "10", read: 720, why: "total" },
      { number: "20007", name: "Kim", at: { date: "2026-10-02" }, sheet: "8", read: 240, why: "total" },
      { number: "20007", name: "Kim", at: { date: "2026-10-04" }, sheet: "8", read: 0, why: "total" },
    ]);
    // Without a total, more than eight basic hours beside overtime may hold it twice.
    const bare = read(HEAD, `20007|Kim|${BASIC}|10|10|8|`, `||${OVER}|2||2|`);
    expect(bare.checks).toEqual([{ number: "20007", name: "Kim", at: { date: "2026-10-01" }, sheet: `${BASIC}: 10 · ${OVER}: 2`, read: 720, why: "basicOverEight" }]);
    expect(read(HEAD, `20007|Kim|${BASIC}|10|||`, `||${OVER}|2|||`, `||${TOTAL}|12|||`).checks).toEqual([]);
  });

  test("a total column is compared by row, by title or by person, whichever the sheet adds up", () => {
    const head = `${HEAD}|${TOTAL}`;
    const off = (...lines: string[]) => read(head, ...lines).checks!.map((x) => ["title" in x.at ? x.at.title : x.at.date, x.sheet, x.read]);
    expect(off(`20007|Kim|${BASIC}|8|8|||16`, `||${OVER}|1:30||2||3.5`, `||${NIGHT}|1||||1:00`)).toEqual([]);
    expect(off(`20007|Kim|${BASIC}|8|8|||18`, `||${OVER}|||2||`)).toEqual([]);
    expect(off(`20007|Kim|${BASIC}|8|8|||24`, `||${OVER}|||2||20`)).toEqual([[BASIC, "24", 960], [OVER, "20", 120]]);
    // A day of leave may count in the total; nothing makes it smaller than its days.
    expect(off(`20007|Kim|${BASIC}|8|${LEAVE}|||16`)).toEqual([]);
    expect(off(`20007|Kim|${BASIC}|8|${LEAVE}|||7`, `99999|Park|${BASIC}|8||||80`)).toEqual([[BASIC, "7", 480]]);
    // Two halves with one total at the end.
    const halves = [`employeeno|name|rowtype|1|2|3|${TOTAL}`, `20007|Kim|${BASIC}|8|8||`, "|||4|5(Mon)|6|", `20007|Kim|${BASIC}||8|8|32`];
    expect(read(...halves).checks).toEqual([]);
  });

  test("days the sheet holds nothing for are handed back, so an old record is not forgotten", () => {
    const blank = (...lines: string[]) => read(...lines).blank!.map((x) => `${x.r}/${Number(x.date.slice(8))}`);
    expect(blank(HEAD, `20007|Kim|${BASIC}|0|8|-|`, `||${OVER}||||`, `99999|Park|${BASIC}||||`)).toEqual(["0/1", "0/3", "0/4"]);
    // Extra hours alone say nothing of a day's record.
    expect(blank(HEAD, `20007|Kim|${OVER}|0|2||`)).toEqual([]);
  });

  test("a line break inside a cell stays in its cell", () => {
    const p = readPaste(`employeeno\tname\trowtype\t"1\n(Thu)"\t2\n20007\t"Kim\nMin"\t${BASIC}\t8\t"7\n"\n\t\t"${OVER}\n"\t2\t`, ["20007"], october, { r: 0, c: 0 }, planKind);
    expect([values(p), p.refusal, p.left]).toEqual([{ "0/1": "8h+2h", "0/2": "7h" }, null, []]);
  });

  test("two rows of one kind for a day are not added up", () => {
    const p = read(HEAD, `20007|Kim|${OVER}|2|1||`, `20007|Kim|${titles.overtime[1]!}|2|||`);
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
  });
});

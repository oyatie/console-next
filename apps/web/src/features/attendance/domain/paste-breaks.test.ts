// SPDX-License-Identifier: LicenseRef-Proprietary
// Breaks in a pasted sheet: rows of lengths, rows of clock times, several a day.
import { readFileSync } from "node:fs";
import { expect, test } from "vitest";
import entryWords from "../../../../../../backend/crates/attendance/domain/data/entry-words.json" with { type: "json" };
import { attendanceRowTitles, attendanceSheetWords as words } from "../../../../../../packages/i18n/src/catalogs/import-restricted-headers.json" with { type: "json" };
import { parseEntry } from "./grammar";
import { readPaste } from "./grid";
import type { TitleAnswers } from "./paste-titles";

const october = Array.from({ length: 31 }, (_, i) => `2026-10-${String(i + 1).padStart(2, "0")}`);
const [IN, OUT, BASIC] = [words.clockIn[0]!, words.clockOut[0]!, attendanceRowTitles.basic[0]!];
const [WHOLE, BREAK] = words.break as [string, string], [LUNCH, DINNER, NIGHT_MEAL] = words.break.filter((_, i) => [5, 7, 9].includes(i)) as [string, string, string];
const [START, END] = [words.breakStart[2]!, words.breakEnd[2]!], [GO, BACK] = [words.goOut[0]!, words.comeBack[0]!];
type Rows = [title: string, ...values: string[]][];
const paste = (rows: Rows, answers: TitleAnswers = {}) => {
  const days = Math.max(...rows.map((r) => r.length - 1));
  const text = [["employeeno", "name", "rowtype", ...Array.from({ length: days }, (_, i) => i + 1)], ...rows.map((r, i) => (i ? ["", "", ...r] : ["20007", "Kim", ...r]))];
  return readPaste(text.map((r) => r.join("\t")).join("\n"), ["20007"], october, { r: 0, c: 0 }, () => "WORK", answers);
};
/** What a value says: its spans, and the length of its breaks where one was written. */
const says = (value: string) => {
  const p = parseEntry(value, 960);
  return p.ok && p.entry.kind === "TIMES" ? { spans: p.entry.spans.map((s) => [s.start / 60, s.end / 60]), rest: p.entry.rest } : p;
};
const day = (rows: Rows, answers?: TitleAnswers) => {
  const p = paste(rows, answers);
  return { ...says(p.cells[0]?.value ?? ""), left: p.left?.map((x) => x.why), asked: p.titles?.map((x) => x.options) };
};
const ends: Rows = [[IN, "9:00"], [OUT, "18:00"]];
const clean = { left: [], asked: [] };

test("a day with several breaks reads alike typed, as lengths in a sheet and by the clock in a sheet", () => {
  const { days } = JSON.parse(readFileSync("scripts/fixtures/attendance-break-days.json", "utf8")) as { days: { name: string; typed: string[] }[] };
  let compared = 0;
  for (const { name, typed } of days) {
    for (const value of typed) {
      // 9-18/60,15 and 9-18 B 12-13,15-15:15 as a sheet writes them: a clock-in, a clock-out and a row for each break.
      const [, from, to, rest = ""] = /^([\d:]+)-([\d:]+)\+?(?:(?: B |\/)(.+))?$/.exec(value) ?? [];
      if (!from) continue;
      const taken = rest.split(/,| B /).filter(Boolean);
      const rows = taken.flatMap((x, i): Rows => (x.includes("-") ? [[`${BREAK}${i + 1} ${START}`, x.split("-")[0]!], [`${BREAK}${i + 1} ${END}`, x.split("-")[1]!]] : [[`${BREAK}${i + 1}`, x === "0" ? x : /^\d+$/.test(x) ? `${x}m` : x]]));
      const p = paste([[IN, from], [OUT, value.includes("+") ? `${to}+` : to!], ...rows]);
      expect(p.left, `${name}: ${value}`).toEqual([]);
      expect(says(p.cells[0]!.value), `${name}: ${value}`).toEqual(says(value.replaceAll("B", entryWords.words.break_mark[1]!)));
      compared += 1;
    }
  }
  expect(compared).toBeGreaterThan(15);
});

test("the lengths of a day's breaks are added up", () => {
  const nine = { ...clean, spans: [[9, 18]] };
  expect(day([...ends, [BREAK, "1:00"]])).toEqual({ ...nine, rest: 60 });
  expect(day([...ends, [`${BREAK}1`, "15"], [LUNCH, "60"], [`${BREAK}2`, "15"]])).toEqual({ ...nine, rest: 90 });
  expect(day([...ends, [LUNCH, "1:00"], [DINNER, "0:30"], [NIGHT_MEAL, "0:05"]])).toEqual({ ...nine, rest: 95 });
  expect(day([...ends, [WHOLE, "0:05"]])).toEqual({ ...nine, rest: 5 });
});

test("an empty break says nothing, and 0 says that none was taken", () => {
  expect(day([...ends, [BREAK, ""], [LUNCH, "-"]])).toEqual({ ...clean, spans: [[9, 18]], rest: undefined });
  expect(day([...ends, [BREAK, "0"]])).toEqual({ ...clean, spans: [[9, 18]], rest: 0 });
  expect(day([...ends, [BREAK, "0"], [LUNCH, "60"]])).toEqual({ ...clean, spans: [[9, 18]], rest: 60 });
});

test("breaks by the clock are gaps, in rows of starts and ends or as a range", () => {
  const gaps = { ...clean, spans: [[9, 12], [13, 15], [15.5, 18]], rest: undefined };
  expect(day([...ends, [`${BREAK}1 ${START}`, "12:00"], [`${BREAK}1 ${END}`, "13:00"], [`${BREAK}2 ${START}`, "15:00"], [`${BREAK}2 ${END}`, "15:30"]])).toEqual(gaps);
  expect(day([...ends, [`${BREAK}${START}`, "12:00"], [`${BREAK}${END}`, "13:00"], [GO, "15:00"], [BACK, "15:30"]])).toEqual(gaps);
  // The same titles twice are two breaks of the same person.
  expect(day([...ends, [`${BREAK}${START}`, "12:00"], [`${BREAK}${END}`, "13:00"], [`${BREAK}${START}`, "15:00"], [`${BREAK}${END}`, "15:30"]])).toEqual(gaps);
  expect(day([...ends, [BREAK, "12:00~13:00"], [`${BREAK}2`, "15:00 - 15:30"]])).toEqual(gaps);
  // Their length beside their times is the same break, not another one.
  expect(day([...ends, [`${BREAK}${START}`, "12:00"], [`${BREAK}${END}`, "13:00"], [GO, "15:00"], [BACK, "15:30"], [WHOLE, "1:30"]])).toEqual(gaps);
});

test("breaks that do not agree leave the day open", () => {
  const open = { left: ["breaksDiffer"], asked: [] };
  expect(day([...ends, [`${BREAK}${START}`, "12:00"], [`${BREAK}${END}`, "13:00"], [WHOLE, "2:00"]])).toMatchObject(open);
  expect(day([...ends, [`${BREAK}${START}`, "12:00"], [`${BREAK}${END}`, ""]])).toMatchObject(open);
  expect(day([...ends, [GO, "12:00"], [`${BREAK}${END}`, "13:00"]])).toMatchObject(open);
  expect(day([...ends, [BREAK, "yes"]])).toMatchObject(open);
  expect(paste([...ends, [GO, "12:00"]]).cells[0]!.value).toContain(`${GO}: 12:00`);
});

test("plain numbers of ten and more are minutes, smaller ones are asked about once", () => {
  const rows: Rows = [[IN, "9:00", "9:00"], [OUT, "18:00", "18:00"], [LUNCH, "1", "0.5"]];
  expect(paste(rows).titles).toEqual([{ key: LUNCH, title: LUNCH, samples: ["1", "0.5"], options: ["break", "break/m", "none"], reading: null }]);
  expect(paste(rows, { [LUNCH]: "break" }).cells.map((x) => says(x.value))).toEqual([{ spans: [[9, 18]], rest: 60 }, { spans: [[9, 18]], rest: 30 }]);
  // A count of meals.
  const meals = paste(rows, { [LUNCH]: "none" });
  expect(meals.cells.map((x) => says(x.value))).toEqual([{ spans: [[9, 18]], rest: undefined }, { spans: [[9, 18]], rest: undefined }]);
  expect(meals.ignoredRows).toEqual([LUNCH]);
  // A title nobody here knows may be a break too.
  expect(day([...ends, ["tea", "0:20"]], { tea: "break" })).toMatchObject({ spans: [[9, 18]], rest: 20, left: [] });
});

test("a break that is not entered is named", () => {
  // Hours are written without their breaks, so a sheet of hours has no use for them.
  const hours = paste([[BASIC, "8", "8"], [BREAK, "1:00", "1:00"]]);
  expect(hours).toMatchObject({ left: [], ignoredRows: [BREAK] });
  expect(hours.cells.map((x) => x.value)).toEqual(["8h", "8h"]);
  const still = paste([[IN, "9:00", "9:00", ""], [OUT, "18:00", "", ""], [BREAK, "1:00", "1:00", "1:00"]]);
  expect(still.cells.map((x) => x.value.at(-1))).toEqual(["0", "-"]);
  expect(still.left?.map((x) => [x.date.slice(8), x.words, x.why])).toEqual([["02", `${BREAK}: 1:00`, "breakWithoutTimes"], ["03", `${BREAK}: 1:00`, "breakWithoutTimes"]]);
  expect(still.ignoredRows).toEqual([]);
  // None taken on a day nobody worked is no loss.
  expect(paste([[IN, "9:00", ""], [OUT, "18:00", ""], [BREAK, "1:00", "0"]]).left).toEqual([]);
});

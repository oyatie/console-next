// SPDX-License-Identifier: LicenseRef-Proprietary
// A pasted month with a row per kind of hours (basic, overtime, night, holiday) under each person: a day's rows become
// one value of the entry grammar. A day they do not settle keeps the sheet's own words, refused until someone types it,
// and every value that finds no place is handed back with its person and its reason. The sheet's own totals are compared
// with what was read.
import entryWords from "../../../../../../backend/crates/attendance/domain/data/entry-words.json" with { type: "json" };
import { typedHours } from "./buckets";
import { parseDraft, type DraftCode } from "./grammar";
import { amount } from "./grammar-amount";
import { breaksOf } from "./grammar-clock";
import type { PasteResult } from "./grid";
import type { SheetRow, Who } from "./paste-rows";
import { ADDS, breakOf, isPlain, isTotalRow, readTitles, titleKey, type HourKind, type RowReading, type TitleAnswers } from "./paste-titles";

type LeftWhy = DraftCode | "rowTitle" | "rowsClash" | "noBasicHours" | "breaksDiffer" | "breakWithoutTimes" | "clockOutOnly" | "employeeNumberRequired";
/** Values of one person's day that need a look: `words` are the sheet's, each after the title of its row. `r`: the person's row in the grid. */
export type PasteLeft = { r?: number; number: string; name: string; date: string; words: string; why: LeftWhy };
/** Where the sheet and what was read of it disagree: a person's day, or the total of one row. */
export type PasteCheck = { number: string; name: string; at: { date: string } | { title: string }; sheet: string; read: number; why: "total" | "basicOverEight" };
/** `reading` null: a row without a title, or one not entered. */
type Part = { title: string; value: string; reading: RowReading | null; untitled: boolean };

const none = (value: string) => /^[-\u{2013}\u{2014}]?$/u.test(value.trim());
const EXCEL_TIME = /^0?\.\d+$/;

/** Hours of a row as minutes, or null. `0.5` is half an hour here, unless the sheet writes its hours as parts of a day. */
function minutesOf(value: string, reading: RowReading, partsOfDay: boolean): number | null {
  if (reading.endsWith("/m") && isPlain(value)) return /^\d{1,4}$/.test(value.trim()) ? Number(value) : null;
  return amount(value) ?? (partsOfDay ? null : amount(`${value}h`));
}

/** What a total may say in minutes: a plain whole number is hours or minutes, whichever fits. */
function totalOf(value: string): number[] {
  const m = /^(\d{1,5})(?::([0-5]\d)|\.(\d{1,2}))?$/.exec(value.trim());
  if (!m) return [];
  const hours = Number(m[1]) * 60 + (m[2] ? Number(m[2]) : 0) + (m[3] ? Number(`0.${m[3]}`) * 60 : 0);
  return m[2] || m[3] ? [hours] : [hours, Number(m[1])];
}
const near = (total: readonly number[], read: number) => total.some((x) => Math.abs(x - read) < 1);

const isBreak = ({ reading }: { reading: RowReading | null }) => reading?.startsWith("break") === true;
/** A day's breaks as they are written after its clock times: all lengths added up, or each one's own times. Null when they do not say one thing. */
function breakText(parts: readonly Part[], partsOfDay: boolean): string | null {
  const ranges: string[] = [], [mark] = entryWords.words.break_mark;
  let length: number | null = null;
  for (const pair of Map.groupBy(parts.filter((p) => p.reading === "breakStart" || p.reading === "breakEnd"), (p) => breakOf(p.title)!.pair).values()) {
    const [starts, ends] = [pair.filter((p) => p.reading === "breakStart"), pair.filter((p) => p.reading === "breakEnd")];
    if (starts.length !== ends.length) return null;
    ranges.push(...starts.map((p, i) => `${p.value}-${ends[i]!.value}`));
  }
  for (const { value, reading } of parts) {
    if (reading !== "break" && reading !== "break/m") continue;
    const times = value.normalize("NFKC").replace(/\s*[-~\u{2013}\u{301c}]\s*/gu, "-"), minutes = minutesOf(value, reading, partsOfDay);
    if (times.includes("-")) ranges.push(times);
    else if (minutes === null) return null;
    else length = (length ?? 0) + minutes;
  }
  if (!ranges.length) return length === null ? "" : length > 0 && length < 10 ? ` ${mark} 0:0${length}` : `/${length}`;
  // Their length beside their times has to be the same breaks.
  const spans = breaksOf(ranges.join(","));
  if (length !== null && (typeof spans === "string" || spans.reduce((n, s) => n + s.end - s.start, 0) !== length)) return null;
  return ` ${mark} ${ranges.join(",")}`;
}

type Day = { parts: Part[]; planKind: string | undefined; basicRows: boolean; clockRows: boolean; partsOfDay: boolean };
/** One day's rows as a value of the grammar with the minutes worked in it (none for clock times and codes), or why they are none. */
function settle({ parts, planKind, basicRows, clockRows, partsOfDay }: Day): { value: string; worked?: number; basic?: number } | { why: LeftWhy } {
  const known = parts.filter((p) => p.reading !== null && !isBreak(p));
  const kinds = known.map((p) => p.reading!.replace("/m", "") as HourKind | "in" | "out");
  if (new Set(kinds).size < known.length) return { why: "rowsClash" };
  const raw = (kind: HourKind | "in" | "out") => known[kinds.indexOf(kind)]?.value;
  if (raw("in") !== undefined) {
    const breaks = raw("out") === undefined ? "" : breakText(parts.filter(isBreak), partsOfDay);
    return breaks === null ? { why: "breaksDiffer" } : { value: `${raw("in")}-${raw("out") ?? ""}${breaks}` };
  }
  if (raw("out") !== undefined) return { why: "clockOutOnly" };
  // A code or clock times typed in the basic row are the day's value by themselves.
  if (known.length === 1 && kinds[0] === "basic" && minutesOf(known[0]!.value, known[0]!.reading!, partsOfDay) === null) return { value: known[0]!.value };
  const min = { basic: 0, overtime: 0, night: 0, holiday: 0 };
  for (const [i, p] of known.entries()) {
    const m = minutesOf(p.value, p.reading!, partsOfDay);
    if (m === null) return { why: EXCEL_TIME.test(p.value) ? "excel_fraction" : "entry_unreadable" };
    for (const to of ADDS[kinds[i] as HourKind]) min[to] += m;
  }
  const { basic, overtime, night, holiday } = min, work = holiday || basic;
  if (holiday && basic) return { why: "rowsClash" };
  // With basic rows a planned day without basic hours would be a day away: that is not guessed.
  if (!work && (!overtime || (basicRows && planKind === "WORK"))) return { why: "noBasicHours" };
  // A sheet of extra hours only adds to the schedule. With basic rows or on a day off, overtime alone is all there is.
  const added = !work && !basicRows && (planKind === undefined || planKind === "WORK" || planKind === "NO_SCHEDULE");
  if (added && (planKind !== "WORK" || clockRows || known.length < parts.length)) return { why: "noBasicHours" };
  return { worked: work + overtime, basic, value: [
    `${added ? "" : work ? typedHours(work) : "0h"}${overtime ? `+${typedHours(overtime)}` : ""}`,
    ...(holiday ? [entryWords.words.holiday.at(-1)!] : []),
    ...(night ? [entryWords.words.night[0]!, typedHours(night)] : []),
  ].join(" ") };
}

/** The rows whose own total column does not hold what the row adds up to. A day written as a word may count up to 8 hours. */
function rowTotals(rows: readonly SheetRow[], readingOf: (row: SheetRow) => RowReading | null, partsOfDay: boolean): PasteCheck[] {
  const read = rows.flatMap((row) => {
    const reading = readingOf(row);
    if (row.who.total || row.who.r === undefined || !reading || !(reading.replace("/m", "") in ADDS)) return [];
    const minutes = row.all.filter((x) => !none(x)).map((x) => minutesOf(x, reading, partsOfDay));
    return [{ row, night: reading.startsWith("night"), sum: minutes.reduce<number>((n, m) => n + (m ?? 0), 0), words: minutes.filter((m) => m === null).length }];
  });
  const byPerson = Map.groupBy(read, ({ row }) => row.who);
  return read.flatMap(({ row, sum, words }) => {
    const total = totalOf(row.total), { number, name } = row.who;
    if (!total.length) return [];
    // One total may stand for the title in every block of the sheet, or for all the hours of the person.
    const mine = byPerson.get(row.who)!, add = (some: typeof mine) => some.reduce((n, x) => n + x.sum, 0);
    const may = [sum, add(mine.filter((x) => titleKey(x.row.title) === titleKey(row.title))), add(mine.filter((x) => x.row.days === row.days && !x.night)), add(mine.filter((x) => !x.night))];
    const fits = may.some((m) => near(total, m) || (words > 0 && total.some((x) => x > m && x <= m + words * 480)));
    return fits ? [] : [{ number, name, at: { title: row.title }, sheet: row.total, read: sum, why: "total" as const }];
  });
}

/** Reads the rows of hours. `planKind`: the kind of a person's planned day. `answers`: what the titles nobody here knows were said to be. */
export function readHourRows(rows: readonly SheetRow[], days: readonly string[], planKind: (r: number, date: string) => string | undefined, answers: TitleAnswers): Omit<PasteResult, "ignoredColumns"> {
  const { reading, asked } = readTitles(rows.filter((row) => !row.who.total).map((row) => ({ title: row.title, values: row.all })), answers);
  const nothing = { cells: [], identities: [], matched: 0, missing: [], titles: asked, refusal: null };
  if (asked.some((x) => x.reading === null)) return nothing;
  // A row with a number and no title is the day itself.
  const readingOf = (row: SheetRow): RowReading | null => (row.title ? reading.get(titleKey(row.title)) ?? null : row.numbered ? "basic" : null);
  const has = (...some: RowReading[]) => rows.some((row) => !row.who.total && some.includes(readingOf(row)!));
  const partsOfDay = rows.some((row) => readingOf(row) && row.all.some((value) => /^0?\.\d{3,}$/.test(value)));
  const [basicRows, clockRows] = [has("basic", "basic/m"), has("in", "out")];
  const people = new Map<Who, Map<string, Part[]>>(), sums = new Map<Who, Map<string, string>>(), missing = new Set<string>(), ignoredRows = new Set<string>();
  for (const row of rows) {
    const { who, title } = row, read = readingOf(row);
    if (who.total) {
      ignoredRows.add(who.number || who.name);
      continue;
    }
    if (isTotalRow(title)) {
      ignoredRows.add(title);
      sums.set(who, new Map([...(sums.get(who) ?? []), ...row.values.map((x) => [x.date, x.value] as const)]));
      continue;
    }
    if (read === "none") ignoredRows.add(title);
    const own = people.get(who) ?? new Map<string, Part[]>();
    people.set(who, own);
    // A break of 0 says that none was taken; other hours of 0 say nothing.
    const says = read === "in" || read === "out" || isBreak({ reading: read });
    for (const { date, value } of row.values) {
      if (none(value) || (!says && minutesOf(value, read === null || read === "none" ? "basic" : read, partsOfDay) === 0)) continue;
      own.set(date, [...(own.get(date) ?? []), { title, value, reading: read === "none" ? null : read, untitled: read === null }]);
    }
  }
  const cells: PasteResult["cells"] = [], identities: PasteResult["identities"] = [], left: PasteLeft[] = [], checks: PasteCheck[] = [], untitled: { r: number; date: string }[] = [];
  for (const [who, own] of people) {
    const { number, name, department, r } = who, total = sums.get(who) ?? new Map<string, string>();
    if (!own.size && !total.size) continue;
    if (number && r === undefined) {
      missing.add([number, name].filter(Boolean).join(" "));
      continue;
    }
    if (r !== undefined) identities.push({ r, name, department });
    for (const [date, all] of own) {
      const say = (parts: readonly Part[]) => parts.map((p) => [p.title, p.value].filter(Boolean).join(": ")).join(" · ");
      const give = (parts: readonly Part[], why: LeftWhy) => left.push({ r, number, name, date, words: say(parts), why });
      if (r === undefined) {
        give(all, "employeeNumberRequired");
        continue;
      }
      const unknown = all.filter((p) => p.untitled);
      if (unknown.length) {
        give(unknown, "rowTitle");
        untitled.push({ r, date });
      }
      // Clock times say the hours themselves, so the hours beside them are not entered twice.
      const clocked = all.some((p) => p.reading === "in" || p.reading === "out");
      // A break is taken off clock times; hours are written without it. One that finds no times is named.
      const lost = all.some((p) => p.reading === "in") && all.some((p) => p.reading === "out") ? [] : all.filter((p) => isBreak(p) && minutesOf(p.value, p.reading!, partsOfDay) !== 0);
      if (lost.length && clockRows) give(lost, "breakWithoutTimes");
      else for (const p of lost) ignoredRows.add(p.title);
      const parts = all.filter((p) => (clocked ? p.reading === null || p.reading === "in" || p.reading === "out" || isBreak(p) : !isBreak(p)));
      for (const p of all) if (!parts.includes(p) && !isBreak(p)) ignoredRows.add(p.title);
      const known = parts.filter((p) => p.reading !== null);
      if (known.every(isBreak)) continue;
      const day = settle({ parts, planKind: planKind(r, date), basicRows, clockRows, partsOfDay });
      const read = "value" in day ? parseDraft(day.value, undefined, false, { kind: planKind(r, date), hours: true }) : null;
      cells.push({ r, c: days.indexOf(date), date, value: "value" in day ? day.value : say(known) });
      const sum = total.get(date);
      if ("why" in day) give(known, day.why);
      else if (read && !read.ok) give(known, read.code);
      else if (day.worked !== undefined) {
        if (sum && !near(totalOf(sum), day.worked)) checks.push({ number, name, at: { date }, sheet: sum, read: day.worked, why: "total" });
        else if (!sum && day.basic! > 480 && day.worked > day.basic!) checks.push({ number, name, at: { date }, sheet: say(known), read: day.worked, why: "basicOverEight" });
      }
    }
    for (const [date, sum] of total) if (r !== undefined && !own.has(date) && totalOf(sum).some((x) => x > 0)) checks.push({ number, name, at: { date }, sheet: sum, read: 0, why: "total" });
  }
  checks.push(...rowTotals(rows.filter((row) => !isTotalRow(row.title)), readingOf, partsOfDay));
  return { cells, identities, matched: identities.length, missing: [...missing], ignoredRows: [...ignoredRows], left, checks, titles: asked, blank: basicRows || clockRows ? blankDays(rows, [...cells, ...untitled]) : [], refusal: cells.length ? null : "noCells" };
}

/** The days a sheet has for a person and says nothing of. */
export function blankDays(rows: readonly SheetRow[], said: readonly { r: number; date: string }[]): { r: number; date: string }[] {
  const seen = new Set(said.map((x) => `${x.r}|${x.date}`)), blank: { r: number; date: string }[] = [];
  for (const { who: { r, total }, days } of rows) {
    if (r === undefined || total) continue;
    for (const date of days) {
      if (seen.has(`${r}|${date}`)) continue;
      seen.add(`${r}|${date}`);
      blank.push({ r, date });
    }
  }
  return blank;
}

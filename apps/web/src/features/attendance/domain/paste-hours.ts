// SPDX-License-Identifier: LicenseRef-Proprietary
// A pasted month with a row per kind of hours (basic, overtime, night, holiday) under each person: a day's rows become
// one value of the entry grammar. A day they do not settle keeps the sheet's own words, refused until someone types it,
// and every value that finds no place is handed back with its person and its reason.
import entryWords from "../../../../../../backend/crates/attendance/domain/data/entry-words.json" with { type: "json" };
import { attendanceRowTitles } from "../../../../../../packages/i18n/src/catalogs/import-restricted-headers.json" with { type: "json" };
import { typedHours } from "./buckets";
import { amount, parseDraft, type DraftCode } from "./grammar";
import type { PasteResult } from "./grid";

type Kind = "in" | "out" | "basic" | "overtime" | "night" | "holiday" | "holidayOvertime";
type LeftWhy = DraftCode | "rowTitle" | "rowsClash" | "noBasicHours" | "clockOutOnly" | "employeeNumberRequired";
/** Values of one person's day that need a look: `words` are the sheet's, each after the title of its row. */
export type PasteLeft = { number: string; name: string; date: string; words: string; why: LeftWhy };
/** A row under the titles of the sheet: `side` when it holds clock times. */
type Row = { number: string; name: string; department: string; title: string; side: "in" | "out" | null; values: { c: number; date: string; value: string }[] };
type Part = { kind: Kind | null; title: string; value: string };

const bare = (s: string) => s.normalize("NFKC").toLocaleLowerCase().replace(/[\s:：·]/g, "");
export const label = (s: string) => bare(s.normalize("NFKC").replace(/\([^)]*\)/g, ""));
const isTotal = (s: string) => attendanceRowTitles.total.includes(label(s));
const KINDS = new Map((["basic", "overtime", "night", "holiday", "holidayOvertime"] as const).flatMap((kind) => attendanceRowTitles[kind].map((title) => [title, kind] as const)));
/** What stands in brackets may tell two rows apart (holiday hours within 8 and beyond), else it is a remark. */
const kindOf = (title: string) => KINDS.get(bare(title).replace(/[()]/g, "")) ?? KINDS.get(label(title)) ?? null;

/** The column of row titles in a sheet that does not name it: most of what it holds are titles. */
export function rowTitleColumn(rows: readonly (readonly string[])[], taken: readonly number[]): number {
  const width = Math.max(0, ...rows.map((row) => row.length));
  return Array.from({ length: width }, (_, col) => col).findIndex((col) => {
    const held = taken.includes(col) ? [] : rows.map((row) => row[col] ?? "").filter((x) => x.trim());
    return held.filter((x) => kindOf(x) || isTotal(x)).length * 2 > held.length;
  });
}

const none = (value: string) => /^[-\u{2013}\u{2014}]?$/u.test(value.trim());
const EXCEL_TIME = /^0?\.\d+$/;
/** Hours of a row as minutes, or null. `0.5` is half an hour here, unless the sheet writes its hours as parts of a day. */
const minutesOf = (value: string, partsOfDay: boolean) => amount(value) ?? (partsOfDay ? null : amount(`${value}h`));

type Day = { parts: Part[]; planKind: string | undefined; basicRows: boolean; clockRows: boolean; partsOfDay: boolean };
/** One day's rows as a value of the grammar, or why they are none. */
function settle({ parts, planKind, basicRows, clockRows, partsOfDay }: Day): { value: string } | { why: LeftWhy } {
  const known = parts.filter((p) => p.kind !== null);
  if (new Set(known.map((p) => p.kind)).size < known.length) return { why: "rowsClash" };
  const raw = (kind: Kind) => known.find((p) => p.kind === kind)?.value;
  if (raw("in") !== undefined) return { value: `${raw("in")}-${raw("out") ?? ""}` };
  if (raw("out") !== undefined) return { why: "clockOutOnly" };
  const basic = raw("basic");
  // A code or clock times typed in the basic row are the day's value by themselves.
  if (basic !== undefined && known.length === 1 && minutesOf(basic, partsOfDay) === null) return { value: basic };
  const min: Partial<Record<Kind, number>> = {};
  for (const p of known) {
    const m = minutesOf(p.value, partsOfDay);
    if (m === null) return { why: EXCEL_TIME.test(p.value) ? "excel_fraction" : "entry_unreadable" };
    min[p.kind!] = m;
  }
  const { overtime = 0, night = 0 } = min, holiday = (min.holiday ?? 0) + (min.holidayOvertime ?? 0);
  if (holiday && min.basic) return { why: "rowsClash" };
  const work = holiday || (min.basic ?? 0);
  if (!work && !overtime) return { why: "noBasicHours" };
  // A sheet of extra hours only adds to the schedule. With basic rows or on a day off, overtime alone is all there is.
  const added = !work && !basicRows && (planKind === undefined || planKind === "WORK" || planKind === "NO_SCHEDULE");
  if (added && (planKind !== "WORK" || clockRows || known.length < parts.length)) return { why: "noBasicHours" };
  return { value: [
    `${added ? "" : work ? typedHours(work) : "0h"}${overtime ? `+${typedHours(overtime)}` : ""}`,
    ...(holiday ? [entryWords.words.holiday.at(-1)!] : []),
    ...(night ? [entryWords.words.night[0]!, typedHours(night)] : []),
  ].join(" ") };
}

/** Reads the rows of hours, or null when no row is titled as one. `planKind`: the kind of a person's planned day. */
export function readHourRows(rows: readonly Row[], byNumber: ReadonlyMap<string, number>, planKind: (r: number, date: string) => string | undefined): Omit<PasteResult, "ignoredColumns"> | null {
  const kinds = rows.map((row) => row.side ?? (row.title ? kindOf(row.title) : row.number ? "basic" : null));
  if (!rows.some((row) => kindOf(row.title))) return null;
  const partsOfDay = rows.some((row, i) => kinds[i] && !row.side && row.values.some(({ value }) => /^0?\.\d{3,}$/.test(value)));
  const [basicRows, clockRows] = [kinds.includes("basic"), kinds.includes("in") || kinds.includes("out")];
  type Person = { number: string; name: string; department: string; r: number | undefined; days: Map<string, { c: number; parts: Part[] }> };
  const people = new Map<string, Person>(), missing = new Set<string>(), ignoredRows = new Set<string>();
  // A row with neither number nor name goes on with the person above it. Above the first person it belongs to the titles,
  // unless it holds hours: then it is somebody's the sheet does not name.
  let person: Person | "total" | null = null;
  for (const [i, { number, name, department, title, side, values }] of rows.entries()) {
    if (number || (name && (person === null || person === "total" || name !== person.name)) || (person === null && kinds[i])) {
      const total: boolean = isTotal(number) || (!number && isTotal(name));
      if (total) ignoredRows.add(number || name);
      const key: string = `${number}|${number ? "" : name}`;
      person = total ? "total" : people.get(key) ?? { number, name, department, r: byNumber.get(number), days: new Map() };
      if (person !== "total") people.set(key, person);
    }
    if (person === null || person === "total") continue;
    if (isTotal(title)) {
      ignoredRows.add(title);
      continue;
    }
    for (const { c, date, value } of values) {
      if (!side && (none(value) || minutesOf(value, partsOfDay) === 0)) continue;
      const day = person.days.get(date) ?? { c, parts: [] };
      day.parts.push({ kind: kinds[i]!, title, value });
      person.days.set(date, day);
    }
  }
  const cells: PasteResult["cells"] = [], identities: PasteResult["identities"] = [], left: PasteLeft[] = [];
  for (const { number, name, department, r, days } of people.values()) {
    if (!days.size) continue;
    if (number && r === undefined) {
      missing.add([number, name].filter(Boolean).join(" "));
      continue;
    }
    if (r !== undefined) identities.push({ r, name, department });
    for (const [date, { c, parts: all }] of days) {
      const say = (parts: readonly Part[]) => parts.map((p) => [p.title, p.value].filter(Boolean).join(": ")).join(" · ");
      const give = (parts: readonly Part[], why: LeftWhy) => left.push({ number, name, date, words: say(parts), why });
      if (r === undefined) {
        give(all, "employeeNumberRequired");
        continue;
      }
      const unknown = all.filter((p) => p.kind === null);
      if (unknown.length) give(unknown, "rowTitle");
      // Clock times say the hours themselves, so the hours beside them are not entered twice.
      const clocked = all.some((p) => p.kind === "in" || p.kind === "out");
      const parts = all.filter((p) => !clocked || p.kind === null || p.kind === "in" || p.kind === "out");
      for (const p of all) if (!parts.includes(p)) ignoredRows.add(p.title);
      const known = parts.filter((p) => p.kind !== null);
      if (!known.length) continue;
      const day = settle({ parts, planKind: planKind(r, date), basicRows, clockRows, partsOfDay });
      const read = "value" in day ? parseDraft(day.value, undefined, false, { kind: planKind(r, date), hours: true }) : null;
      cells.push({ r, c, date, value: "value" in day ? day.value : say(known) });
      if ("why" in day) give(known, day.why);
      else if (read && !read.ok) give(known, read.code);
    }
  }
  return { cells, identities, matched: identities.length, missing: [...missing], ignoredRows: [...ignoredRows], left, refusal: cells.length ? null : "noCells" };
}

// SPDX-License-Identifier: LicenseRef-Proprietary
// The days of a pasted sheet. Every column of days gets its real date before a value is read. A bare number is a day of
// the open month; a month written in the heading, or a run past the end of a month (30, 1, 2), says another one, and
// weekdays have to fit. A further line of days starts a block of its own. What stays uncertain refuses the sheet.
import { attendanceSheetWords } from "../../../../../../packages/i18n/src/catalogs/import-restricted-headers.json" with { type: "json" };
import { NAME_TITLES, NUMBER_TITLES } from "../../../ui/sheet-grid/titles";
import { isRowTitle, isTotal, label } from "./paste-titles";

/** A heading and the rows under it: the columns by what they hold (-1 for none) and the date of each column of days. */
export type PasteBlock = {
  id: number; name: number; department: number; role: number;
  days: { col: number; date: string }[];
  /** Every column of days, those of other months too. */
  dayCols: number[];
  /** The other columns with a title, role columns aside. */
  others: { col: number; title: string }[];
  rows: (readonly string[])[];
};
export type DayRefusal = "employeeNumberHeader" | "dayHeaderRequired" | "wrongMonth" | "dayOutsideMonth" | "duplicateDay" | "uncertainDays";

const { date: DATE_TITLES, department: DEPARTMENT_TITLES, rowType: ROLE_TITLES, year: YEAR, month: MONTH, day: DAY, weekday: WEEKDAY, weekdays: WEEKDAYS } = attendanceSheetWords;
const compact = (s: string) => s.normalize("NFKC").replace(/\s/g, "");
const titled = (row: readonly string[], titles: readonly string[]) => row.findIndex((x) => titles.some((title) => label(x).startsWith(title)));

// Sunday first, as Date counts them.
const LATIN_WEEKDAYS = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"].flatMap((short, i) => [[short, i], [`${short}${["", "", "s", "nes", "rs", "", "ur"][i]}day`, i]] as const);
const NAMED = new Map<string, number>([...WEEKDAYS.flatMap((day, i) => [[day, i], [`${day}${WEEKDAY}`, i]] as const), ...LATIN_WEEKDAYS]);
const weekdayOf = (text: string) => NAMED.get(compact(text).toLowerCase()) ?? -1;
const DAY_LABEL = new RegExp(`^(?:(?:(\\d{4})[-./${YEAR}])?(\\d{1,2})([-./${MONTH}]))?(\\d{1,2})${DAY}?$`);
const TITLE_MONTH = new RegExp(`((?:19|20)\\d{2})\\s*${YEAR}\\s*(\\d{1,2})\\s*${MONTH}`, "g");

/** `month`: months from the open one, where the heading says it. */
type Label = { col: number; text: string; day: number; month?: number; weekday: number; /** 1.5 may be hours, 10/1 and 1(Thu) are days. */ sure: boolean };

/** The day a heading's cell names, or null. */
function labelOf(text: string, col: number, open: string): Label | null {
  const [, core = "", note = ""] = /^(.*?)(?:\(([^)]*)\))?$/.exec(compact(text)) ?? [];
  const m = DAY_LABEL.exec(core);
  // 9-21 without a year may as well be hours.
  if (!m || Number(m[4]) === 0 || (m[3] === "-" && !m[1])) return null;
  const [year, month] = open.split("-").map(Number) as [number, number];
  const apart = m[2] === undefined ? undefined : m[1] ? (Number(m[1]) - year) * 12 + Number(m[2]) - month : ((Number(m[2]) - month + 18) % 12) - 6;
  const weekday = weekdayOf(note);
  return { col, text: text.trim(), day: Number(m[4]), month: apart, weekday, sure: weekday >= 0 || m[1] !== undefined || (m[3] !== undefined && m[3] !== ".") };
}

/** Whether a day follows the end of a month. */
const past = (l: Label, before: Label | undefined) => before !== undefined && l.day === 1 && before.day >= 28;
const runsOn = (labels: readonly Label[]) => labels.some((l, i) => l.month !== undefined || past(l, labels[i - 1]));

/** Dates for a line of days, null for an empty column of a day its month does not have. Null when none or several readings fit. */
function datesOf(labels: readonly Label[], open: string, holds: (col: number) => boolean, titles: ReadonlySet<number>): (string | null)[] | null {
  const [year, month] = open.split("-").map(Number) as [number, number];
  const at = (apart: number, day: number) => new Date(Date.UTC(year, month - 1 + apart, day));
  const read = (first: number) => {
    let apart = first;
    const dates: (string | null)[] = [], months: number[] = [];
    for (const [i, l] of labels.entries()) {
      const before = labels[i - 1];
      // Only the end of a month is followed by the next one.
      const next = past(l, before) && at(apart, before!.day + 1).getUTCMonth() !== at(apart, 1).getUTCMonth() ? apart + 1 : null;
      if (l.month !== undefined) {
        if (before && before.month === undefined && l.month !== apart && l.month !== next) return null;
        apart = l.month;
      } else if (past(l, before)) {
        if (next === null) return null;
        apart = next;
      }
      const date = at(apart, l.day), exists = date.getUTCDate() === l.day;
      if (exists ? l.weekday >= 0 && l.weekday !== date.getUTCDay() : holds(l.col)) return null;
      dates.push(exists ? date.toISOString().slice(0, 10) : null);
      months.push(apart);
    }
    const bare = labels.some((l) => l.month === undefined);
    return bare && titles.size && !months.some((m) => titles.has(m)) ? null : dates;
  };
  const fits = (labels[0]!.month !== undefined ? [labels[0]!.month] : runsOn(labels) ? [-1, 0] : [0]).map(read).filter((dates) => dates !== null);
  return fits.length === 1 ? fits[0]! : null;
}

type Found = Omit<PasteBlock, "days" | "dayCols"> & {
  labels: Label[]; titles: Set<number>; head: readonly string[];
  /** Days of the heading that a further line of days leaves empty. */
  spare: { col: number; title: string }[];
};
const people = (block: Found) => [block.id, block.name, block.department, block.role];

/** The days from one label of a line to the next. */
const step = (before: Label, l: Label) => (past(l, before) ? 1 : ((l.month ?? before.month ?? 0) - (before.month ?? l.month ?? 0)) * 31 + l.day - before.day);

/** The longest part of a row that counts days on and passes over no column of the heading's days, other than for the days left out. */
function countedOn(labels: readonly Label[], block: Found): Label[] {
  const other = new Set(block.others.map((o) => o.col)), runs: Label[][] = [[]];
  for (const l of labels) {
    if (l.day > 31 || people(block).includes(l.col)) continue;
    const run = runs.at(-1)!, before = run.at(-1), on = before && step(before, l);
    const passed = before ? block.labels.filter((h) => h.col > before.col && h.col < l.col).length : 0;
    // Below a title such as the total only the very next day can be one.
    if (on && on >= 1 && on <= (other.has(l.col) ? 1 : 7) && (passed === 0 || on === passed + 1)) run.push(l);
    else runs.push([l]);
  }
  const longest = runs.reduce((a, b) => (b.length > a.length ? b : a));
  return longest.length < 5 ? longest.filter((l) => !other.has(l.col)) : longest;
}

/** Whether `run` makes its row a line of days: yes, no, or neither for certain. A row with an employee number or a known title is a person's. */
function dayLine(row: readonly string[], run: readonly Label[], block: Found): "yes" | "no" | "unclear" {
  if (!run.length || /\d/.test(row[block.id] ?? "")) return "no";
  const cols = new Set(run.map((l) => l.col)), beside = row.map((x) => x.trim()).flatMap((x, col) => (x && !cols.has(col) ? [{ x, col }] : []));
  const words = beside.filter(({ x, col }) => x !== block.head[col]?.trim() && (!isTotal(x) || people(block).includes(col))), strange = words.filter(({ x }) => !DATE_TITLES.includes(label(x)));
  if (strange.some(({ x }) => isRowTitle(x))) return "no";
  const single = run.slice(1).filter((l, i) => step(run[i]!, l) === 1).length, one = single === run.length - 1;
  const same = run.length === block.labels.length && run.every((l, i) => step(block.labels[i]!, l) === 0), high = run.some((l) => l.day > 24);
  const five = run.length >= 5 && single * 2 >= run.length - 1, more = beside.some(({ x, col }) => /\d/.test(x) && block.labels.some((l) => l.col === col));
  // Five numbers that count on are no hours once they reach fifteen, whatever word stands beside them; among other numbers they may be.
  if (five && (same || run.some((l) => l.day >= 15))) return more ? "unclear" : "yes";
  if (more) return "no";
  if (run.some((l) => l.sure)) return strange.length && run.length === 1 ? "no" : "yes";
  if (strange.length) return five || (one && run.length > 2) || (high && (run.length > 1 || strange.some(({ col }) => col === block.name))) ? "unclear" : "no";
  if (run.some((l) => l.month !== undefined)) return five ? "yes" : "no";
  if (same || (words.length && run.length > 1)) return "yes";
  // Hours can count on as well (8, 9), but not five times in a row or past a day.
  if (run.length > 1 && one) return five || high ? "yes" : "unclear";
  return five || high ? "unclear" : "no";
}

/** Whether another line of days stands under one that nobody's row follows: two rows for each person, which would all take the days of the second. */
const stacked = (block: Found, next: readonly Label[]) =>
  block.rows.every((row) => [...people(block), ...block.labels.map((l) => l.col)].every((col) => !row[col]?.trim()))
  && !(next.length === block.labels.length && next.every((l, i) => step(block.labels[i]!, l) === 0));

/**
 * The blocks of a sheet with titles, null for one without. `outside`: the days of other months that hold something.
 * A refusal names the days it is about.
 */
export function readBlocks(rows: readonly (readonly string[])[], days: readonly string[]): { blocks: PasteBlock[]; outside: string[] } | { refusal: DayRefusal; days?: string } | null {
  const open = days[0]!.slice(0, 7), [year, month] = open.split("-").map(Number) as [number, number];
  const found: Found[] = [], above: (readonly string[])[] = [];
  const name = (labels: readonly Label[]) => (labels.length > 1 ? `${labels[0]!.text}–${labels.at(-1)!.text}` : labels[0]!.text);
  // The rows of a block that say nothing of a day, where the title of the next one stands.
  const quiet = (block: Found) => block.rows.filter((row) => block.labels.every((l) => !row[l.col]?.trim()));
  const monthsIn = (lines: readonly (readonly string[])[]) => new Set([...lines.map((x) => x.join(" ")).join(" ").matchAll(TITLE_MONTH)].map((m) => (Number(m[1]) - year) * 12 + Number(m[2]) - month));
  let headed = false;
  for (const row of rows) {
    const block = found.at(-1), labels = row.flatMap((text, col) => labelOf(text, col, open) ?? []);
    const [id, nameCol, department, role] = [NUMBER_TITLES, NAME_TITLES, DEPARTMENT_TITLES, ROLE_TITLES].map((titles) => titled(row, titles)) as [number, number, number, number];
    if (id >= 0 || (!block && (nameCol >= 0 || department >= 0))) {
      if (labels.length && id < 0) return { refusal: "employeeNumberHeader" };
      if (labels.length) {
        if (block && stacked(block, labels)) return { refusal: "uncertainDays", days: name(labels) };
        const taken = new Set([id, nameCol, department, role, ...labels.map((l) => l.col)]);
        const others = row.flatMap((x, col) => (x.trim() && !taken.has(col) ? [{ col, title: x.trim() }] : []));
        found.push({ id, name: nameCol, department, role, labels, others, rows: [], titles: monthsIn(block ? quiet(block) : above), head: row, spare: [] });
        continue;
      }
      if (block) return { refusal: "dayHeaderRequired" };
      headed = true;
    }
    if (!block) {
      above.push(row);
      continue;
    }
    const held = block.labels.filter((l) => row[l.col]?.trim());
    if (!block.rows.length && held.length && held.every((l) => weekdayOf(row[l.col]!) >= 0)) {
      block.labels = block.labels.map((l) => ({ ...l, weekday: weekdayOf(row[l.col] ?? "") }));
      continue;
    }
    // The weekdays above a further line of days.
    if (new Set(held.map((l) => weekdayOf(row[l.col]!))).size >= 5 && held.every((l) => weekdayOf(row[l.col]!) >= 0)) continue;
    const next = countedOn(labels, block), line = dayLine(row, next, block);
    if (line === "unclear" || (line === "yes" && stacked(block, next))) return { refusal: "uncertainDays", days: name(next) };
    if (line === "no") {
      block.rows.push(row);
      continue;
    }
    const cols = new Set([...people(block), ...next.map((l) => l.col)]), empty = (o: { col: number }) => !cols.has(o.col) && !row[o.col]?.trim();
    const others = [...block.others.filter(empty), ...row.flatMap((x, col) => (x.trim() && !cols.has(col) ? [{ col, title: x.trim() }] : []))];
    const spare = [...block.spare, ...block.labels.map((l) => ({ col: l.col, title: l.text }))].filter(empty);
    found.push({ ...block, labels: next, others, spare, rows: [], titles: monthsIn(quiet(block)) });
  }
  if (!found.length) return headed ? { refusal: "dayHeaderRequired" } : null;
  const blocks: PasteBlock[] = [], outside = new Set<string>(), seen = new Map<string, boolean>(), last = new Date(Date.UTC(year, month, 0)).getUTCDate();
  for (const { labels, titles, head: _, spare, ...block } of found) {
    const holds = (col: number) => block.rows.some((row) => row[col]?.trim());
    const dates = datesOf(labels, open, holds, titles);
    if (!dates) {
      const refusal = runsOn(labels) ? "uncertainDays" : labels.some((l) => l.day > last && holds(l.col)) ? "dayOutsideMonth" : "wrongMonth";
      return { refusal, days: name(labels) };
    }
    const dated = labels.flatMap(({ col }, i) => (dates[i] ? [{ col, date: dates[i] }] : []));
    if (new Set(dated.map((d) => d.date)).size < dated.length) return { refusal: "duplicateDay" };
    // A block that goes back to days no block had, as 21-30 and then 1-20, may run over a month, unless its days say which they are.
    const sure = labels.some((l) => l.month !== undefined || l.weekday >= 0);
    const back = dated.filter((d) => [...seen].some(([date, known]) => date > d.date && !(known && sure)));
    if (back.length && back.every((d) => !seen.has(d.date))) return { refusal: "uncertainDays", days: name(labels) };
    for (const { date } of dated) seen.set(date, sure && seen.get(date) !== false);
    for (const { col, date } of dated) if (!days.includes(date) && holds(col)) outside.add(date);
    blocks.push({ ...block, others: [...block.others, ...spare.filter((o) => holds(o.col))], days: dated.filter((d) => days.includes(d.date)), dayCols: labels.map((l) => l.col) });
  }
  return blocks.some((block) => block.days.length) ? { blocks, outside: [...outside].sort() } : { refusal: "wrongMonth" };
}

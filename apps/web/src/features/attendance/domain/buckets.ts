// SPDX-License-Identifier: LicenseRef-Proprietary
// Hours without clock times as work lines: each line an amount with its overtime, night and holiday chips, kept as worked
// minutes by the flags they carry (AttendanceDeclaredHours). The server classifies them on every read; this only adds up
// what was entered.
import { parseEntry } from "./grammar";

type Flags = { overtime: boolean; night: boolean; holiday: boolean };
export const BUCKETS = ["plain", "night", "overtime", "overtime_night", "holiday", "holiday_night", "holiday_overtime", "holiday_overtime_night"] as const;
export type BucketKey = (typeof BUCKETS)[number];
export type Buckets = Partial<Record<BucketKey, number>>;
export const EXTRAS = ["break", "late", "early", "away"] as const;
type Extra = (typeof EXTRAS)[number];
export type Line = Flags & { id: number; amount: string };

type Counted = { actual_worked_minutes: number; overtime_minutes: number; night_minutes: number; holiday_minutes: number };
const COUNTED = { worked: "actual_worked_minutes", overtime: "overtime_minutes", night: "night_minutes", holiday: "holiday_minutes" } as const;
/** The figures the server counts differently for a day after a correction, in reading order. */
export const countedChanges = (before: Counted, after: Counted) =>
  (Object.keys(COUNTED) as (keyof typeof COUNTED)[]).map((key) => ({ key, before: before[COUNTED[key]], after: after[COUNTED[key]] })).filter((x) => x.before !== x.after);

/** Minutes in the form the timesheet takes them back: "8h", "8h30m", "30m". */
export const typedHours = (min: number) => (min < 60 ? `${min}m` : `${Math.floor(min / 60)}h${min % 60 ? `${min % 60}m` : ""}`);

const bucketOf = (f: Flags): BucketKey => BUCKETS[(f.holiday ? 4 : 0) + (f.overtime ? 2 : 0) + (f.night ? 1 : 0)]!;
const flagsOf = (k: BucketKey): Flags => {
  const i = BUCKETS.indexOf(k);
  return { holiday: i >= 4, overtime: (i & 2) > 0, night: (i & 1) > 0 };
};

/** Worked minutes and the minutes carrying each flag: a minute that is overtime and night counts in both. */
export function totals(b: Buckets) {
  const out = { worked: 0, overtime: 0, night: 0, holiday: 0 };
  for (const k of BUCKETS) {
    const m = b[k] ?? 0;
    const f = flagsOf(k);
    out.worked += m;
    if (f.overtime) out.overtime += m;
    if (f.night) out.night += m;
    if (f.holiday) out.holiday += m;
  }
  return out;
}

const NIGHT = [{ start: 0, end: 360 }, { start: 1320, end: 1800 }, { start: 2760, end: 2880 }];

// A line reads as the grid reads a cell, so 9-6 is refused there and here alike; 22-07+ crosses midnight.
const readLine = (raw: string) => parseEntry(raw, undefined, false, { hours: true });

/**
 * A line's amount through the entry grammar: a duration (2h, 2:00, 2h30m, 150m) or a clock range (19-21, 19:00~21:00, 22-07+
 * across midnight). A range fixes where the minutes fall, so it brings its own night minutes (22:00–06:00); a duration
 * brings none (`night` null, the chip says). Null when unreadable.
 */
export function amountOf(raw: string): { minutes: number; night: number | null } | null {
  if (!raw.trim()) return null;
  const read = readLine(raw);
  if (!read.ok) return null;
  const e = read.entry;
  if (e.kind === "DECLARED") return e.work !== null && e.work > 0 && !e.overtime && !e.holiday && !e.night ? { minutes: e.work, night: null } : null;
  if (e.kind !== "TIMES") return null;
  const overlap = (a: { start: number; end: number }, b: { start: number; end: number }) => Math.max(0, Math.min(a.end, b.end) - Math.max(a.start, b.start));
  // A break typed after the range comes out of its middle.
  const rest = e.rest ?? 0, one = e.spans[0]!, middle = one.start + Math.floor((one.end - one.start - rest) / 2);
  const spans = rest ? [{ start: one.start, end: middle }, { start: middle + rest, end: one.end }] : e.spans;
  return {
    minutes: spans.reduce((n, w) => n + w.end - w.start, 0),
    night: spans.reduce((n, w) => n + NIGHT.reduce((m, x) => m + overlap(w, x), 0), 0),
  };
}

/** The grammar's refusal of a line, so a backwards range says what the grid says; null when it reads. */
export const lineRefusal = (raw: string) => {
  const read = readLine(raw);
  return read.ok ? null : read.code;
};

/** Minutes not worked (break, late, early, away): a bare number is minutes, else a duration; null when unreadable or a clock range. */
export const durationOf = (raw: string) => {
  if (/^\d+$/.test(raw.trim())) {
    // Nothing not worked is left blank, and no day holds more than its minutes.
    const m = Number(raw.trim());
    return m > 0 && m <= 1440 ? m : null;
  }
  // A bare decimal would be hours beside whole numbers that are minutes: refused rather than guessed.
  if (/^\d*\.\d+$/.test(raw.trim())) return null;
  const a = amountOf(raw);
  return a && a.night === null ? a.minutes : null;
};

/** Approved overtime as typed ("1:20", "1.5", "80m"): whole minutes, or null when it is not a positive duration. */
export const overtimeMinutesOf = (raw: string) => {
  const a = amountOf(raw);
  return a && a.night === null && a.minutes > 0 ? a.minutes : null;
};

/** The lines as buckets; blank lines count for nothing; null while a line is unreadable. */
export function bucketsOf(lines: readonly Line[]): Buckets | null {
  const out: Buckets = {};
  const add = (k: BucketKey, m: number) => {
    if (m > 0) out[k] = (out[k] ?? 0) + m;
  };
  for (const line of lines) {
    if (!line.amount.trim()) continue;
    const a = amountOf(line.amount);
    if (!a) return null;
    if (a.night === null) add(bucketOf(line), a.minutes);
    else {
      add(bucketOf({ ...line, night: true }), a.night);
      add(bucketOf({ ...line, night: false }), a.minutes - a.night);
    }
  }
  return out;
}

/** The lines an entry's buckets open with: one per bucket entered, or one plain blank line. */
export function linesOf(b: Buckets | undefined): Line[] {
  const lines = BUCKETS.filter((k) => (b?.[k] ?? 0) > 0).map((k, id) => ({ id, amount: typedHours(b![k]!), ...flagsOf(k) }));
  return lines.length ? lines : [{ id: 0, amount: "", overtime: false, night: false, holiday: false }];
}

/** Hours as they are sent and stored (AttendanceDeclaredHours): the worked buckets and the minutes not worked. */
type Hours = Buckets & Partial<Record<Extra, number>>;
export type HoursDraft = { lines: Line[]; extras: Record<Extra, string> };

/** The draft an entry's hours open with: its lines and not-worked minutes, or one blank plain line. */
export function draftOf(d?: Hours): HoursDraft {
  const extra = (k: Extra) => (d?.[k] ? typedHours(d[k]) : "");
  return { lines: linesOf(d), extras: { break: extra("break"), late: extra("late"), early: extra("early"), away: extra("away") } };
}

/** The body a draft sends: null while a line or field cannot be read or no minute is worked. */
export function hoursBody(draft: HoursDraft): Hours | null {
  const worked = bucketsOf(draft.lines);
  if (!worked || totals(worked).worked === 0) return null;
  const out: Hours = { ...worked };
  for (const k of EXTRAS) {
    if (!draft.extras[k].trim()) continue;
    const m = durationOf(draft.extras[k]);
    if (m === null) return null;
    out[k] = m;
  }
  return out;
}

/** True when a line or field holds text that cannot be read (as opposed to nothing entered yet). */
export const unreadable = (draft: HoursDraft) =>
  draft.lines.some((l) => l.amount.trim() && !amountOf(l.amount)) || EXTRAS.some((k) => draft.extras[k].trim() && durationOf(draft.extras[k]) === null);

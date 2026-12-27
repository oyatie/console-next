// SPDX-License-Identifier: LicenseRef-Proprietary
// The clock times of the entry grammar (grammar.ts): one clock, ranges of them, and the break written with them.
// The server's half is attendance domain records/grammar_clock.rs.
import entryWords from "../../../../../../backend/crates/attendance/domain/data/entry-words.json" with { type: "json" };
import { amount } from "./grammar-amount";
import type { Window } from "./minutes";

const WORDS = entryWords.words;
type ClockCode = "entry_unreadable" | "overnight_without_marker" | "spans_overlap" | "break_outside_times";

const MERIDIEM = new RegExp(`^(${[...WORDS.am, ...WORDS.pm, "am", "pm"].join("|")})\\s*`, "iu");
const MERIDIEM_AFTER = /\s*(am|pm)$/i;
/** The AM/PM word before a clock, or am/pm after it (9pm): whether it is the afternoon, and the clock without it. */
function meridiem(raw: string): { pm: boolean | null; rest: string } {
  const before = MERIDIEM.exec(raw), after = before ? null : MERIDIEM_AFTER.exec(raw), word = (before ?? after)?.[1];
  return { pm: word === undefined ? null : WORDS.pm.includes(word) || word.toLowerCase() === "pm", rest: before ? raw.slice(before[0].length) : after ? raw.slice(0, after.index) : raw };
}
/**
 * `9`, `09`, `9:30`, `09.30`, `0930`, `9` + hour mark, with an optional AM/PM word → minutes; 24:00 only as 1440. A `late` end
 * (no AM/PM word) may run to 47:59, the next day in shift-sheet notation. `carry` is the half-day an hour without AM/PM reads in.
 */
export function clock(raw: string, late = false, carry: boolean | null = null): number | null {
  let { pm, rest: s } = meridiem(raw.trim());
  pm ??= carry;
  const mark = WORDS.hour_mark.find((w) => s.endsWith(w));
  const whole = mark !== undefined;
  if (mark) s = s.slice(0, -mark.length).trimEnd();
  const m = whole ? /^(\d{1,2})$/.exec(s) : (/^(\d{1,2})(?:[:.](\d{2}))?$/.exec(s) ?? /^(\d{2})(\d{2})$/.exec(s));
  if (!m) return null;
  let h = Number(m[1]);
  const min = m[2] === undefined ? 0 : Number(m[2]);
  if (pm !== null) {
    if (h < 1 || h > 12) return null;
    h = (h % 12) + (pm ? 12 : 0);
  }
  const t = h * 60 + min;
  return min < 60 && (t <= 1440 || (late && pm === null && t < 2880)) ? t : null;
}

const BREAK_MARK = new RegExp(WORDS.break_mark.join("|"), "gu");
/** One length of break: under 10 counts hours, else minutes, or with its units. */
const lengthOf = (text: string) => (/^\d\d$/.test(text) ? Number(text) : amount(text));
/** Lengths added up, null when one is none. */
export const sumOf = (texts: readonly string[], read: (text: string) => number | null) => texts.reduce<number | null>((sum, text) => {
  const one = read(text.trim());
  return sum === null || one === null ? null : sum + one;
}, 0);

/**
 * The breaks after the break word (9-18, break word, 1), which may come again before each: lengths added up (60,15), or
 * their own clock times (12-13,15-15:30). Null when malformed.
 */
export function breakSuffix(body: string): { body: string; rest: number | null; range?: string } | null {
  const at = body.search(BREAK_MARK);
  if (at < 0) return { body, rest: null };
  const said = body.slice(at).split(BREAK_MARK).slice(1).map((x) => x.replace(/[ ,]+$/, "").trimStart()).join(",");
  // 22-7, break word, 2-3+ and 22-7+, break word, 2-3 say the same.
  let head = body.slice(0, at).trimEnd();
  if (said.includes("+") && !head.endsWith("+")) head += "+";
  if (said.includes("-")) return { body: head, rest: null, range: said };
  const rest = sumOf(said.replace(/ ?\+$/, "").split(","), lengthOf);
  return rest === null ? null : { body: head, rest };
}

/** The pieces of a value with several ranges. 9-12 13-18: a space separates them only when every piece is a whole range. */
const pieces = (body: string) => (!body.includes(",") && body.includes(" ") && body.split(" ").every((p) => /^[^-]+-[^-]+$/.test(p)) ? body.split(" ") : body.split(","));
/** A piece without the `+` that ends it on the next day. */
const unmarked = (piece: string) => piece.trim().replace(/\+$/, "");
/** A `+` that ends neither side of a piece: overtime typed on clock times. */
export const plusWithin = (body: string) => pieces(body).some((p) => unmarked(p).replace(/\+ ?-/, "-").includes("+"));

/**
 * The ranges of a value, or why they cannot be read. `nextDay`: they run into the next day, so a piece that starts or ends
 * earlier than what comes before it is there. `overnight`: the plan does, so a range alone may.
 */
export function spansOf(body: string, nextDay: boolean, overnight: boolean): Window[] | ClockCode {
  const parts = pieces(body);
  const wrap = nextDay || (overnight && parts.length === 1);
  const spans: Window[] = [];
  let shift = 0;
  for (const piece of parts) {
    const part = unmarked(piece), plus = part !== piece.trim();
    const [from, b, more] = part.split("-");
    if (b === undefined || more !== undefined) return "entry_unreadable";
    // 23-7+,7:30+-9:30+: the second one starts the next day.
    const a = unmarked(from!), later = a !== from!.trim();
    if (later) shift = 1440;
    let [s0, e0] = [clock(a), clock(b, !plus)];
    if (s0 === null || e0 === null) return "entry_unreadable";
    // An hour without AM/PM takes the one written on the other end when that keeps the range in order: PM7-9 and 7-9pm read
    // 19:00-21:00, 9-5pm stays 09:00-17:00. A range marked for the next day (+) is read as written.
    const [ha, hb] = [meridiem(a.trim()).pm, meridiem(b.trim()).pm];
    const carried = plus || later || (ha === null) === (hb === null) ? null : ha === null ? clock(a, false, hb) : clock(b, false, ha);
    if (carried !== null && (ha === null ? carried < e0 : carried > s0)) [s0, e0] = ha === null ? [carried, e0] : [s0, carried];
    let start = s0 + shift;
    let end = e0 + shift;
    const prev = spans.at(-1)?.end;
    if (prev !== undefined && start < prev && nextDay && shift === 0) {
      shift = 1440;
      start += 1440;
      end += 1440;
    }
    // 7:52-8:12+ is a day and twenty minutes, not twenty minutes.
    if (plus && end < 1440) end += 1440;
    else if (end <= start) {
      if (!wrap || end >= 1440) return "overnight_without_marker";
      end += 1440;
    }
    if (start >= end || start >= 2880 || end > 2880 || (spans.length === 0 && start >= 1440)) return "entry_unreadable";
    if (prev !== undefined && start < prev) return "spans_overlap";
    spans.push({ start, end });
  }
  return spans;
}

/** The times around breaks written by the clock: 9-18 with 15:00-15:30 is 9-15 and 15:30-18. */
export function around(spans: Window[], breaks: readonly Window[]): Window[] | ClockCode {
  let out = spans;
  const [first, last] = [spans[0]!.start, spans.at(-1)!.end];
  for (const b of breaks) {
    // Before the start of the day's work, it is the next day's.
    const shift = b.start < first ? 1440 : 0, start = b.start + shift, end = b.end + shift;
    if (start <= first || end >= last) return "break_outside_times";
    out = out.flatMap((w) => [{ start: w.start, end: Math.min(w.end, start) }, { start: Math.max(w.start, end), end: w.end }].filter((x) => x.start < x.end));
  }
  return out;
}

/** The breaks written by the clock, in any order. Which day one lies on is seen from the times around it. */
export function breaksOf(ranges: string): Window[] | ClockCode {
  const out: Window[] = [];
  for (const piece of pieces(ranges.replace(/\+(?=[ ,-]|$)/g, ""))) {
    const read = spansOf(piece, true, true);
    if (typeof read === "string") return read;
    out.push(...read);
  }
  return out;
}

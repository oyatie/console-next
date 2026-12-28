// A day or a rotation slot as typed in the pattern sheet: the kind, the clocks of a working day and its breaks (empty
// until typed; nothing is assumed).
import { parseEntry } from "./grammar";
import { clock, endOf, normalise, parseClock, type Shift, type Window } from "./minutes";
import type { DayKind, DaySpec } from "./pattern";

/** `id` tells one break line from another while lines come and go; it is never sent. */
export type BreakForm = { id: number; start: string; end: string };
export type DayForm = { kind: DayKind | null; start: string; end: string; breaks: BreakForm[] };
export type SlotForm = DayForm & { code: string };

/** The server's limits: breaks in a shift, slots in a cycle, characters in a slot's code. */
export const MAX_BREAKS = 4;
export const MAX_SLOTS = 56;
export const MAX_CODE = 4;

export const blankDay = (kind: DayKind | null = null): DayForm => ({ kind, start: "", end: "", breaks: [{ id: 0, start: "", end: "" }] });
export const blankSlot = (): SlotForm => ({ ...blankDay(), code: "" });

/** A list as typed, without the separator that waits for its next piece. */
const listed = (text: string) => normalise(text).replace(/ ?[,;/]$/, "");
/** One time, also as the entry fields take it: with an hour mark or an AM/PM word. */
function timeOf(text: string): number | null {
  const read = parseEntry(`${text}-`);
  return parseClock(text) ?? (read.ok && read.entry.kind === "CLOCK_IN_ONLY" ? read.entry.start : null);
}
/** Both times typed in a start field (`9-18`), read as in the entry fields, or null when the text is not two halves. */
function halves(text: string): { start: string; end: string } | null {
  const read = parseEntry(listed(text), undefined, false, { overnight: true });
  // A length of break typed after the times has no place in a clock field: the text stays, never the times without it.
  const [range, more] = read.ok && read.entry.kind === "TIMES" && !("rest" in read.entry) ? read.entry.spans : [];
  if (range && !more && range.end - range.start <= 1440) return { start: clock(range.start), end: clock(range.end) };
  const m = /^([^-]+)-([^-]+)$/.exec(listed(text));
  return m && { start: m[1]!.trim(), end: m[2]!.trim() };
}
/** A start and end field as typed, or the two times typed in the start field, which win over an older end. */
const typedIn = <T extends { start: string; end: string }>(w: T): T => ({ ...w, ...halves(w.start) });

/** Whether a field's text is a time, or in a start field two times. */
export const readsAsTime = (text: string, start: boolean) => {
  const both = start ? halves(text) : null;
  return (both ? [both.start, both.end] : [text]).every((x) => timeOf(x) !== null);
};

/**
 * The typed day as the spec the server takes, or null while a clock is missing or unreadable. A time at or before
 * the start is the next day's (21:00–06:00); a break reads the same way from the start. Breaks go in the order they fall.
 */
export function toSpec(d: DayForm): DaySpec | null {
  if (!d.kind) return null;
  if (d.kind !== "WORK") return { kind: d.kind };
  const day = typedIn(d);
  const [a, b] = [timeOf(day.start), timeOf(day.end)];
  if (a === null || b === null) return null;
  const shift: Shift = { start: a, end: endOf(a, b), breaks: [] };
  for (const line of d.breaks.map(typedIn)) {
    if (!line.start && !line.end) continue;
    const [bs, be] = [timeOf(line.start), timeOf(line.end)];
    if (bs === null || be === null) return null;
    const start = bs < a ? bs + 1440 : bs;
    shift.breaks.push({ start, end: endOf(start, be) });
  }
  // Two that touch are one: the server takes no break that starts where another ends.
  shift.breaks = shift.breaks.sort((x, y) => x.start - y.start).reduce<Window[]>((joined, next) => {
    const last = joined.at(-1);
    return last?.end === next.start ? [...joined.slice(0, -1), { ...last, end: next.end }] : [...joined, next];
  }, []);
  return { kind: "WORK", shift };
}

const tidyClock = (text: string) => {
  const m = timeOf(text);
  return m === null ? text : clock(m);
};
/** The day once a field is left: two times typed in one field take their own fields, and every readable time is hh:mm. */
export function tidyDay<T extends DayForm>(d: T): T {
  const tidy = <W extends { start: string; end: string }>(w: W): W => {
    const both = typedIn(w);
    return { ...both, start: tidyClock(both.start), end: tidyClock(both.end) };
  };
  return { ...tidy(d), breaks: d.breaks.map(tidy) };
}

const blank = (b: BreakForm) => !b.start.trim() && !b.end.trim();
const nextId = (breaks: readonly BreakForm[]) => Math.max(-1, ...breaks.map((b) => b.id)) + 1;
export const addBreak = (d: DayForm): DayForm => ({ ...d, breaks: [...d.breaks, { id: nextId(d.breaks), start: "", end: "" }] });
const piecesOf = (text: string) => listed(text).split(/ ?[,;/] ?|(?<=\d[^\d\s-]?) (?=\d)/);
const isBreak = (w: ReturnType<typeof halves>) => w !== null && timeOf(w.start) !== null && timeOf(w.end) !== null;
const others = (d: DayForm, id: number) => d.breaks.filter((b) => b.id !== id && !blank(b)).length;
/** Whether the breaks typed in line `id` are more than a day takes with its other lines. */
export function tooManyBreaks(d: DayForm, id: number): boolean {
  const typed = piecesOf(d.breaks.find((b) => b.id === id)!.start).map(halves);
  return others(d, id) + typed.length > MAX_BREAKS && typed.every(isBreak);
}

/**
 * Text typed in the start of break line `id`. In a list (`12-13, 15-16`, or with `;`, `/` or a space between) each
 * break before the last becomes a line above, so the field being typed in stays the same one and holds what follows;
 * lines with nothing in them are used up. More breaks than fit, or a piece that is not two times, stay in the field as typed;
 * so does a last piece without a digit yet, which may be a word still being composed.
 */
export function typeBreak(d: DayForm, id: number, text: string): DayForm {
  const pieces = piecesOf(text);
  const rest = pieces.pop()!.trimStart();
  const done = pieces.map(halves);
  if (!done.length || !/\d/.test(rest) || others(d, id) + done.length >= MAX_BREAKS || !done.every(isBreak))
    return { ...d, breaks: d.breaks.map((b) => (b.id === id ? { ...b, start: text } : b)) };
  const first = nextId(d.breaks);
  return { ...d, breaks: d.breaks.flatMap((b) => (b.id === id ? [...done.map((w, i) => ({ id: first + i, ...w! })), { id, start: rest, end: "" }] : blank(b) ? [] : [b])) };
}

/** Copies the kind, times and breaks of day `i` to every other day that `takes` it. */
export const copyDay = <T extends DayForm>(days: readonly T[], i: number, takes: (d: T) => boolean): T[] => {
  const { kind, start, end, breaks } = days[i]!;
  return days.map((d, j) => (j !== i && takes(d) ? { ...d, kind, start, end, breaks } : d));
};

/**
 * Whether a word is a cycle written without spaces: three or more of the usual one-letter codes (`DNOR`), or letters
 * that come in runs (`AAABBBCC`), as a name's do not.
 */
const isCycle = (word: string, usual: string) => {
  const letters = [...word];
  return (letters.length > 2 && letters.every((x) => usual.includes(x.toUpperCase()))) || (letters.length > MAX_CODE && letters.filter((x, j) => x === letters[j - 1]).length * 2 >= letters.length - 1);
};

/** The codes a slot's code field holds as typed. A row copied from a spreadsheet is one code a cell, a blank cell too. */
const codesIn = (text: string) => (text.includes("\t") ? text.split("\t").map((x) => x.trim()) : text.split(/[\s,·]+/u).filter(Boolean));
/** Rows copied from a spreadsheet as one row of cells, which a text field would run together where a row ends. */
export function pastedCells(text: string): string {
  const rows = text.replace(/\r?\n$/, "").split(/\r?\n/);
  return rows.join(/\t|\n$/.test(text) || rows.some((r) => !r) ? "\t" : " ");
}
/** Whether the codes typed in slot `i` go past the longest cycle. */
export const tooManyCodes = (text: string, i: number) => i + codesIn(text).length > MAX_SLOTS;

/** The different days entered under a code. */
const daysOf = (slots: readonly SlotForm[], code: string) =>
  code ? [...new Map(slots.flatMap((x) => (x.code.trim() === code && toSpec(x) ? [[JSON.stringify(toSpec(x)), x] as const] : []))).values()] : [];

/**
 * The code field of slot `i` once it is left: several codes are one slot each, and a cycle written as one word one slot
 * a letter unless codes were entered after it. Missing slots are added. A slot that gets another code takes the day
 * entered under that code, or is emptied when there is none or more than one: times never pass to another code by
 * themselves. One code typed over a slot's own renames it. Anything else is this slot's own code, kept as typed when it
 * is too long for one. `usual`: the one-letter codes in common use where the person works.
 */
export function typeCodes(slots: readonly SlotForm[], i: number, text: string, usual: string): SlotForm[] {
  const words = codesIn(text);
  const letters = [...words.join("")];
  const cycle = !text.includes("\t") && words.some((w) => isCycle(w, usual)) && words.every((w) => [...w].length === 1 || isCycle(w, usual)) && slots.slice(i + 1, i + letters.length).every((x) => !x.code.trim());
  const codes = cycle ? letters : words;
  if (i + codes.length > MAX_SLOTS) return slots.map((x, j) => (j === i ? { ...x, code: text } : x));
  const codeAt = (j: number) => (j === i ? codes[0] ?? "" : j > i && j < i + codes.length ? codes[j - i]! : slots[j]!.code);
  // Times entered before their code belong to the code they get.
  const known = slots.map((x, j) => (x.code.trim() ? x : { ...x, code: codeAt(j) }));
  return Array.from({ length: Math.max(slots.length, i + codes.length) }, (_, j) => {
    const [slot, code] = [known[j] ?? blankSlot(), codeAt(j)];
    if (slot.code.trim() === code.trim() && (slot.kind || slots[j]?.code.trim())) return { ...slot, code };
    const [day, other] = daysOf(known, code.trim());
    return { ...(day ? (other ? blankSlot() : day) : j === i && codes.length < 2 ? slot : blankSlot()), code };
  });
}
/** The codes whose slots `typeCodes` left empty because different days were entered under them before. */
export const codesWithTwoDays = (before: readonly SlotForm[], after: readonly SlotForm[]) =>
  [...new Set(after.flatMap((x) => (!x.kind && daysOf(before, x.code.trim()).length > 1 ? [x.code.trim()] : [])))];

/** Moves item `i` by `by` places; a move past either end keeps the order. */
export function moveItem<T>(xs: readonly T[], i: number, by: number): T[] {
  const j = i + by;
  const out = [...xs];
  if (j < 0 || j >= xs.length) return out;
  [out[i], out[j]] = [out[j]!, out[i]!];
  return out;
}

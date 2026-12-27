// A person-day as the screens draw it: the scheduled spans, what was recorded, what was recognised, and the short
// text of a grid cell. Drawing excludes scheduled breaks; the totals are always the server's.
import { ATTENDANCE_MARK, labeled } from "../../../lib/labels";
import type { Shift, Window } from "./minutes";
import { duration } from "./minutes";
import { totals, typedHours, type Buckets } from "./buckets";
import { parseDraft } from "./grammar";

export const GLYPH: Partial<Record<string, string>> = { danger: "▲", warn: "◆", info: "●" };

/** A mark's tone. Hours without clock times classify themselves, so a missing schedule only informs on them. */
export const markTone = (mark: string, declared = false) =>
  declared && mark === "NO_SCHEDULE" ? "info" : labeled(ATTENDANCE_MARK, mark).tone;

/** Scheduled work: the shift without its breaks. */
export function scheduledSpans(shift: Shift | undefined): Window[] {
  if (!shift) return [];
  const out: Window[] = [];
  let at = shift.start;
  for (const b of [...shift.breaks].sort((a, c) => a.start - c.start)) {
    if (b.start > at) out.push({ start: at, end: b.start });
    at = Math.max(at, b.end);
  }
  if (shift.end > at) out.push({ start: at, end: shift.end });
  return out;
}

/** Recorded spans without scheduled breaks (approval never clips the bar). */
export function withoutBreaks(recorded: readonly Window[], breaks: readonly Window[]): Window[] {
  return breaks.reduce<Window[]>((spans, rest) => spans.flatMap((span) => {
    if (rest.end <= span.start || rest.start >= span.end) return [span];
    return [
      ...(span.start < rest.start ? [{ start: span.start, end: rest.start }] : []),
      ...(rest.end < span.end ? [{ start: rest.end, end: span.end }] : []),
    ];
  }), [...recorded]);
}

/** Hours as the grid prints them: "8" for whole hours, else "7:39". */
export const hours = (min: number) => (min % 60 === 0 ? String(min / 60) : duration(min));

/** Hours recorded without clock times as the month cell shows them: "8h", "8h+2", "8h30m+1h30m" (entered overtime after the +). */
export function declaredText(d: Buckets): string {
  const { worked, overtime } = totals(d);
  const plain = worked - overtime;
  if (!overtime) return typedHours(plain);
  // Overtime alone is "0h+2": "+2" would add it to the schedule.
  return `${plain ? typedHours(plain) : "0h"}+${overtime % 60 ? typedHours(overtime) : String(overtime / 60)}`;
}

/** Whether a typed value says what is recorded already. A value that reads the schedule is never known to. */
export function saysTheSame(held: { kind?: string; segments?: readonly Window[]; declared?: Buckets; break_minutes?: number; break_added?: boolean }, value: string): boolean {
  const read = parseDraft(value, undefined, false, { hours: true });
  if (!read.ok || read.entry.kind !== held.kind) return false;
  const { entry } = read;
  // A break the save added is due again for the same times.
  if (entry.kind === "TIMES") return entry.rest === (held.break_added ? undefined : held.break_minutes) && JSON.stringify(entry.spans.map((w) => [w.start, w.end])) === JSON.stringify(held.segments?.map((w) => [w.start, w.end]));
  if (entry.kind === "CLOCK_IN_ONLY") return entry.start === held.segments?.[0]?.start;
  if (entry.kind !== "DECLARED") return entry.kind === "ABSENT" || entry.kind === "OUTSIDE_WORK" || entry.kind === "BUSINESS_TRIP";
  const sum = totals(held.declared ?? {});
  return entry.work !== null && entry.work + entry.overtime === sum.worked && entry.overtime === sum.overtime && entry.night === sum.night && entry.holiday === sum.holiday > 0;
}

/** The words a grid cell shows for a saved entry (the catalog renders the one-letter codes). */
type CellShape =
  | { kind: "hours"; text: string }
  | { kind: "code"; code: "ABSENT" | "OUTSIDE_WORK" | "BUSINESS_TRIP" | "CLOCK_IN_ONLY" | "REST" | "ANNUAL_LEAVE" }
  | { kind: "empty" };

export function cellShape(c: { plan_kind: string; entry_kind?: string; recognised: number; segments?: readonly Window[]; off_work?: string; declared?: Buckets }): CellShape {
  switch (c.entry_kind) {
    case "TIMES":
      return { kind: "hours", text: hours(c.recognised) };
    case "DECLARED":
      return c.declared ? { kind: "hours", text: declaredText(c.declared) } : { kind: "empty" };
    case "ABSENT":
    case "OUTSIDE_WORK":
    case "BUSINESS_TRIP":
    case "CLOCK_IN_ONLY":
      return { kind: "code", code: c.entry_kind };
    default:
      if (c.plan_kind !== "WORK" && c.plan_kind !== "NO_SCHEDULE") return { kind: "code", code: "REST" };
      return c.off_work === "ANNUAL_LEAVE" ? { kind: "code", code: "ANNUAL_LEAVE" } : { kind: "empty" };
  }
}

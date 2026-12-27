// SPDX-License-Identifier: LicenseRef-Proprietary
// Who is at work at one moment of a day: what was recorded where there is a record, the schedule where there is none.
import type { components } from "@console/api/schema";
import type { Window } from "./minutes";

type S = components["schemas"];
type Row = S["AttendanceBoardRow"];
type Board = { groups: readonly Pick<S["AttendanceBoardGroup"], "workplace_id" | "name" | "rows">[] };

const holds = (w: Window, at: number) => w.start <= at && at < w.end;

/** Whether the person is at work at a minute of the day's own date (past 1440 after midnight), and on a scheduled break. */
export function atWork(day: S["AttendanceDay"], at: number): "work" | "break" | null {
  const shift = day.plan.kind === "WORK" || day.plan.holiday_work ? day.plan.shift : undefined;
  const entry = day.entry && day.entry.kind !== "VOID" ? day.entry : undefined;
  const planned = Boolean(shift && !day.off_work && holds(shift, at));
  let present: boolean;
  if (entry?.kind === "TIMES") present = entry.segments.some(w => holds(w, at));
  else if (entry?.kind === "CLOCK_IN_ONLY") present = (entry.segments[0]?.start ?? Infinity) <= at && at < (shift?.end ?? 1440);
  else present = entry?.kind !== "ABSENT" && planned;
  return !present ? null : shift?.breaks.some(w => holds(w, at)) ? "break" : "work";
}

/** `before`: the shift began the day before. `unit`: the department's path under the workplace. */
export type OnDuty = { row: Row; unit: string; before: boolean; resting: boolean };
export type DutyGroup = { id: string | null; name: string; people: OnDuty[] };

/** The people at work at a minute of the day, by workplace in the board's order: the day's own shifts, then the ones of the day before that still run. */
export function onDuty(today: Board, yesterday: Board, at: number): DutyGroup[] {
  const places = new Map<string | null, DutyGroup>();
  const seen = new Set<string>();
  for (const [board, before] of [[today, false], [yesterday, true]] as const) for (const group of board.groups) {
    const [name = "", ...path] = group.name.split(" › ");
    for (const row of group.rows) {
      const now = atWork(row.day, before ? at + 1440 : at);
      if (!now || seen.has(row.employee_id)) continue;
      seen.add(row.employee_id);
      const id = group.workplace_id ?? null;
      const place = places.get(id) ?? { id, name, people: [] };
      places.set(id, place);
      place.people.push({ row, unit: path.join(" › "), before, resting: now === "break" });
    }
  }
  return [...places.values()];
}

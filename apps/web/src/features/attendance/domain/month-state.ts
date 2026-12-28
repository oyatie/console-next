import type { components } from "@console/api/schema";

type MonthState = components["schemas"]["AttendanceMonthState"];

/** What a page of people shows for its month: the state of their days, the lock to act on, the earliest re-lock. */
export type PageState = { state: MonthState["state"]; /** Closed days stand beside days that take writes. */ partly: boolean; lockId: string | null; /** No period lock covers the month of any of them. */ noLock: boolean; relockAt: string | null };

/** A closed month takes no write; a reopened one does until it re-locks (the server decides, this only reads it). */
export const closed = (s: MonthState | undefined) => s?.state === "CLOSED";

/** Closed only while nothing shown takes writes, else partly closed: a closed day beside open ones says so itself. Then reopened; then open. */
export function pageState(states: readonly MonthState[]): PageState {
  const top = states.length > 0 && states.every(closed) ? "CLOSED" : states.some((s) => s.state === "REOPENED") ? "REOPENED" : "OPEN";
  const shown = states.filter((s) => s.state === top);
  const relocks = shown.flatMap((s) => (s.relock_at ? [s.relock_at] : [])).sort();
  return { state: top, partly: top !== "CLOSED" && states.some(closed), lockId: shown.find((s) => s.lock_id)?.lock_id ?? null, noLock: shown.length > 0 && shown.every((s) => s.no_period_lock === true), relockAt: relocks[0] ?? null };
}

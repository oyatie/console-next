import { expect, test } from "vitest";
import { closed, pageState } from "./month-state";

const open = { state: "OPEN" as const };
const shut = (lock_id: string | null, no_period_lock?: boolean) => ({ state: "CLOSED" as const, lock_id, no_period_lock });
const reopened = (lock_id: string, relock_at: string) => ({ state: "REOPENED" as const, lock_id, relock_at });

test("closed only where nothing shown takes writes, with the lock to unlock; partly closed beside days that do", () => {
  expect(pageState([shut(null), shut("l2")])).toEqual({ state: "CLOSED", partly: false, lockId: "l2", noLock: false, relockAt: null });
  expect(pageState([shut("l2"), open, shut(null)])).toEqual({ state: "OPEN", partly: true, lockId: null, noLock: false, relockAt: null });
  expect(pageState([shut("l2"), reopened("l1", "2026-10-20T00:00:00Z")])).toEqual({ state: "REOPENED", partly: true, lockId: "l1", noLock: false, relockAt: "2026-10-20T00:00:00Z" });
});

test("no lock covers the month only where the server says so", () => {
  expect([pageState([shut(null, true)]), pageState([shut(null, true), shut("l1")]), pageState([shut(null)]), pageState([open])].map((s) => s.noLock)).toEqual([true, false, false, false]);
});

test("reopened shows the earliest re-lock; nothing closed is open", () => {
  expect(pageState([open, reopened("l1", "2026-10-21T00:00:00Z"), reopened("l1", "2026-10-20T00:00:00Z")])).toEqual({ state: "REOPENED", partly: false, lockId: "l1", noLock: false, relockAt: "2026-10-20T00:00:00Z" });
  expect(pageState([open, open])).toEqual({ state: "OPEN", partly: false, lockId: null, noLock: false, relockAt: null });
  expect(pageState([])).toEqual({ state: "OPEN", partly: false, lockId: null, noLock: false, relockAt: null });
});

test("only a closed month refuses writes", () => {
  expect([closed(open), closed(shut("l")), closed(reopened("l", "x")), closed(undefined)]).toEqual([false, true, false, false]);
});

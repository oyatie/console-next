// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, expect, test, vi } from "vitest";
import { extractOpenIssues, filterMonthRows, recordsToKeep, summarizeDailyFooter } from "./month-console-summary";

test("the daily footer counts each day under its own date when a person joined in the middle of the month", () => {
  const days = ["2026-12-01", "2026-12-02", "2026-12-03"];
  const row = (from: number, recognised: number) => ({
    cells: days.slice(from).map((date) => ({ date, plan_kind: "WORK", recognised, unrecognised: 0, not_worked: 0 })),
    totals: { recognised: 0, approved: 0, unrecognised: 0, not_worked: 0, blocking: 0, decision: 0 },
  });
  const rows = [row(0, 480), row(2, 540)] as unknown as Parameters<typeof summarizeDailyFooter>[0];
  expect(summarizeDailyFooter(rows, days)).toMatchObject({ workedCount: [1, 1, 2], approvedOtMinutes: [0, 0, 60] });
});

test("a day clocked after the close that needs a decision leads the list, and only another person's record can be kept", () => {
  const days = ["2026-12-01", "2026-12-02"];
  const late = (owed: boolean, entry_id?: string) => ({ clock_difference: { owed, clocked_at: "2026-12-02T12:00:00Z", entry_id } });
  const row = (name: string, own: boolean, over: readonly object[]) => ({
    employee_id: name, employee_number: name, name, own,
    cells: days.map((date, i) => ({ date, plan_kind: "WORK", recognised: 0, unrecognised: 0, not_worked: 0, ...over[i] })),
    totals: { recognised: 0, approved: 0, unrecognised: 0, not_worked: 0, blocking: 0, decision: 0 },
  });
  const rows = [
    row("a", false, [{ marks: ["NO_RECORD"] }, late(true, "kept")]),
    row("b", true, [late(true, "own"), {}]),
    row("c", false, [late(false, "as scheduled"), {}]),
    row("d", false, [{}, late(true)]),
  ] as unknown as Parameters<typeof extractOpenIssues>[0];
  expect(extractOpenIssues(rows).map(x => [x.name, x.mark])).toEqual([["b", "CLOCK_DIFFERENCE"], ["a", "CLOCK_DIFFERENCE"], ["d", "CLOCK_DIFFERENCE"], ["a", "NO_RECORD"]]);
  expect(filterMonthRows(rows, "issues").map(r => r.name)).toEqual(["a", "b", "d"]);
  // A count of the banner opens the days it counted, and only those.
  const counted = (filter: "owed" | "as_scheduled") => [filterMonthRows(rows, filter).map(r => r.name), extractOpenIssues(rows, filter).map(x => `${x.name} ${x.date}`)];
  expect(counted("owed")).toEqual([["a", "b", "d"], ["b 2026-12-01", "a 2026-12-02", "d 2026-12-02"]]);
  expect(counted("as_scheduled")).toEqual([["c"], ["c 2026-12-01"]]);
  expect(recordsToKeep(rows, days).map(x => x.entry_id)).toEqual(["kept"]);
  expect(recordsToKeep(rows, days.slice(0, 1))).toEqual([]);
});

afterEach(() => { vi.useRealTimers(); });
// Work on a day off that was only clocked carries no mark of the server, and is in no hours: nothing else names it.
test("a day with clock times and no record is listed as such once it is over, whatever was planned", () => {
  vi.useFakeTimers({ now: new Date("2026-12-04T12:00:00+09:00") });
  const plans = [["WORK", ["NO_RECORD"]], ["WEEKLY_HOLIDAY", []], ["NO_SCHEDULE", ["NO_SCHEDULE"]], ["WORK", []]] as const;
  const days = plans.map((_, i) => `2026-12-0${i + 1}`);
  const cells = plans.map(([plan_kind, marks], i) => ({ date: days[i], plan_kind, marks, clocked: true, recognised: 0, unrecognised: 0, not_worked: 0 }));
  const totals = { recognised: 0, approved: 0, unrecognised: 0, not_worked: 0, blocking: 0, decision: 0 };
  const row = (name: string, own: readonly object[]) => ({ employee_id: name, employee_number: name, name, own: false, cells: own, totals });
  const settled = { ...cells[1], clock_difference: { owed: false, clocked_at: "2026-12-03T00:00:00Z" } };
  const rows = [row("a", cells), row("b", [cells[1]!]), row("c", [settled])] as unknown as Parameters<typeof extractOpenIssues>[0];
  const listed = extractOpenIssues(rows);
  expect(listed.map((x) => `${x.name} ${x.date.slice(8)} ${x.mark}`).sort()).toEqual(["a 01 CLOCKED", "a 02 CLOCKED", "a 03 NO_SCHEDULE", "b 02 CLOCKED"]);
  // Work on a day off needs a decision, as it does once recorded.
  expect(listed.filter((x) => x.tone === "warn").map((x) => x.date.slice(8))).toEqual(["02", "02"]);
  expect(filterMonthRows(rows, "issues").map((r) => r.name)).toEqual(["a", "b"]);
  expect(summarizeDailyFooter(rows, days).issueCount).toBe(4);
});

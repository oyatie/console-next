// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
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
  const late = (owed: boolean, entry_id?: string) => ({ after_close: { owed, clocked_at: "2026-12-02T12:00:00Z", entry_id } });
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
  expect(extractOpenIssues(rows).map(x => [x.name, x.mark])).toEqual([["b", "AFTER_CLOSE"], ["a", "AFTER_CLOSE"], ["d", "AFTER_CLOSE"], ["a", "NO_RECORD"]]);
  expect(filterMonthRows(rows, "issues").map(r => r.name)).toEqual(["a", "b", "d"]);
  // A count of the banner opens the days it counted, and only those.
  const counted = (filter: "owed" | "as_scheduled") => [filterMonthRows(rows, filter).map(r => r.name), extractOpenIssues(rows, filter).map(x => `${x.name} ${x.date}`)];
  expect(counted("owed")).toEqual([["a", "b", "d"], ["b 2026-12-01", "a 2026-12-02", "d 2026-12-02"]]);
  expect(counted("as_scheduled")).toEqual([["c"], ["c 2026-12-01"]]);
  expect(recordsToKeep(rows, days).map(x => x.entry_id)).toEqual(["kept"]);
  expect(recordsToKeep(rows, days.slice(0, 1))).toEqual([]);
});

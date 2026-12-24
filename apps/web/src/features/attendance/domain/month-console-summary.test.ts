// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { summarizeDailyFooter } from "./month-console-summary";

test("the daily footer counts each day under its own date when a person joined in the middle of the month", () => {
  const days = ["2026-12-01", "2026-12-02", "2026-12-03"];
  const row = (from: number, recognised: number) => ({
    cells: days.slice(from).map((date) => ({ date, plan_kind: "WORK", recognised, unrecognised: 0, not_worked: 0 })),
    totals: { recognised: 0, approved: 0, unrecognised: 0, not_worked: 0, blocking: 0, decision: 0 },
  });
  const rows = [row(0, 480), row(2, 540)] as unknown as Parameters<typeof summarizeDailyFooter>[0];
  expect(summarizeDailyFooter(rows, days)).toMatchObject({ workedCount: [1, 1, 2], approvedOtMinutes: [0, 0, 60] });
});

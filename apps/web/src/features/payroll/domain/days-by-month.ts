// SPDX-License-Identifier: LicenseRef-Proprietary
import { monthWindow } from "../../../reference/periods/domain/window";

type Days = { from: string; to: string };

/** Runs of days by the calendar month they are entered in, earliest first: each month's first and last of them. */
export function daysByMonth(runs: readonly Days[]): (Days & { month: string })[] {
  const months = new Map<string, Days>();
  for (const run of runs) {
    for (const month of new Set([run.from.slice(0, 7), run.to.slice(0, 7)])) {
      const { periodStart, periodEnd } = monthWindow(month);
      const from = run.from > periodStart ? run.from : periodStart, to = run.to < periodEnd ? run.to : periodEnd;
      const had = months.get(month);
      months.set(month, { from: had && had.from < from ? had.from : from, to: had && had.to > to ? had.to : to });
    }
  }
  return [...months].map(([month, days]) => ({ month, ...days })).sort((a, b) => a.month.localeCompare(b.month));
}

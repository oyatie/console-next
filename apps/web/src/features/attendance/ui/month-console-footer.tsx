// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import type { GridFooterRow } from "../../../ui/person-day-grid/person-day-grid";
import type { GridRow } from "../api";
import { hours } from "../domain/day";
import { duration } from "../domain/minutes";
import { summarizeDailyFooter } from "../domain/month-console-summary";

/** The rows under the month grid: how many people worked each day, and the approved overtime where there is any. */
export function monthFooterRows(rows: readonly GridRow[], days: readonly string[]): readonly GridFooterRow[] {
  if (rows.length === 0) return [];
  const daily = summarizeDailyFooter(rows, days);
  const total = (minutes: number) => (minutes ? duration(minutes) : "–");
  return [
    {
      key: "worked-headcount",
      label: t("attendance.monthConsole.grid.footer.workedHeadcount"),
      day: (c) => daily.workedCount[c] || null,
      tail: [
        total(daily.recognisedMinutes),
        total(daily.outsideMinutes),
        total(daily.unapprovedMinutes),
        daily.issueCount > 0 ? t("attendance.count", { count: daily.issueCount }) : "–",
      ],
    },
    ...(daily.approvedOtMinutes.some((m) => m > 0)
      ? [
          {
            key: "approved-ot",
            label: t("attendance.monthConsole.grid.footer.approvedOvertime"),
            day: (c: number) => (daily.approvedOtMinutes[c] ? hours(daily.approvedOtMinutes[c]!) : null),
            tail: [null, null, null, null],
          },
        ]
      : []),
  ];
}

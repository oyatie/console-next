// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import type { PayrollException } from "../api";
import { shiftTime } from "../domain/run-lifecycle";

/** The days a person clocked after the close, each with whether pay may be due for it. */
export function LateClockDays({ days }: { days: PayrollException["detail"]["late_clock_days"] }) {
  if (!days) return null;
  if (!days.length) return <div>{t("payrollRun.exceptions.lateRecorded")}</div>;
  const at = (minutes: number | null) => minutes === null ? "" : shiftTime(minutes);
  return days.map(({ work_date, in_minutes, out_minutes, owed }) => (
    <div key={work_date}>
      <time dateTime={work_date}>{fmtDate(work_date)}</time>
      {[
        ...(out_minutes === null ? [at(in_minutes), t("attendanceRecords.mark.MISSING_OUT")] : [`${at(in_minutes)}–${at(out_minutes)}`]),
        owed && t("payrollRun.exceptions.lateOwed"),
      ].filter(Boolean).map(part => ` · ${part}`)}
    </div>
  ));
}

// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtDate, fmtNumber } from "@console/i18n/format";
import type { PayrollException } from "../api";
import { exceptionSummary } from "../present";

/** What an exception of a run is about, and the reason it was answered with. */
export function ExceptionAbout({ exc }: { exc: PayrollException }) {
  return (
    <>
      <div>{exceptionSummary(exc)}</div>
      {exc.detail.attendance_holds?.map(hold => <div key={`${hold.entry_id}-${hold.from_minutes}-${hold.to_minutes}`}>
        <time dateTime={hold.work_date}>{fmtDate(hold.work_date)}</time>{" · "}
        {t("payrollRun.exceptions.interval", { start: shiftTime(hold.from_minutes), end: shiftTime(hold.to_minutes) })}
        {hold.prior_rejection_reason && <> · {hold.prior_rejection_reason}</>}
        <details><summary>{t("payrollRun.exceptions.workEvidence")}</summary>
          <div>{t("payrollRun.exceptions.entry", { id: hold.entry_id })}</div>
          {hold.prior_rejection_id && <div>{t("payrollRun.exceptions.rejection", { id: hold.prior_rejection_id })}</div>}
        </details>
      </div>)}
      {exc.detail.declared_holds?.map(hold => <div key={hold.entry_id}>
        <time dateTime={hold.work_date}>{fmtDate(hold.work_date)}</time>{" · "}
        {t("payrollRun.exceptions.typed", { hours: `${Math.floor(hold.minutes / 60)}:${String(hold.minutes % 60).padStart(2, "0")}` })}
        <details><summary>{t("payrollRun.exceptions.workEvidence")}</summary>
          <div>{t("payrollRun.exceptions.entry", { id: hold.entry_id })}</div>
        </details>
      </div>)}
      {exc.amount_delta_won != null && (
        <div className="muted">{t("payroll.employee.won", { amount: fmtNumber(exc.amount_delta_won) })}</div>
      )}
      {exc.resolved_reason && <div className="muted">{exc.resolved_reason}</div>}
    </>
  );
}

function shiftTime(minutes: number) {
  return String(Math.floor(minutes / 60)).padStart(2, "0") + ":" + String(minutes % 60).padStart(2, "0");
}

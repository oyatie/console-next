// SPDX-License-Identifier: LicenseRef-Proprietary
import { Fragment } from "react";
import { t } from "@console/i18n";
import { fmtDate, fmtMinutes, fmtMonth, fmtNumber } from "@console/i18n/format";
import type { PayrollException } from "../api";
import { daySpan, pensionReason } from "../present";

/** What an exception of a run asks, in one line. */
export function ExceptionSummary({ exc }: { exc: PayrollException }) {
  const base = t(`payrollRun.exceptions.kind.${exc.kind}`);
  const { unlisted_days = [], awaited_days = [], uncounted_days = [] } = exc.detail;
  if (unlisted_days.length || awaited_days.length || uncounted_days.length) {
    return [
      ...unlisted_days.map((days) => t("payrollRun.exceptions.unlistedDays", { span: daySpan(days) })),
      ...awaited_days.map((days) =>
        t("payrollRun.exceptions.awaitedDays", { span: daySpan(days), group: days.pay_group ?? t("payrollRun.exceptions.anotherGroup") })),
      ...uncounted_days.map((days) =>
        t(days.counted_in ? "payrollRun.exceptions.uncountedEarlier" : "payrollRun.exceptions.uncountedDays",
          { span: daySpan(days), hours: fmtMinutes(days.scheduled_minutes), month: fmtMonth(days.counted_in) })),
    ].join(" · ");
  }
  if (exc.detail.continues_won != null) return t("payrollRun.exceptions.pensionAfter60", { age: exc.detail.over_65 ? 65 : 60 });
  if (exc.detail.pension_not_insured) return t("payrollRun.exceptions.pensionNotInsured");
  const hours = typeof exc.detail.overtime_hours === "number" ? exc.detail.overtime_hours : null;
  if (exc.kind === "OVERTIME_ALLOWANCE") {
    const open = exc.detail.overtime_open_minutes ? t("payrollRun.exceptions.overtimeOpen", { hours: fmtMinutes(exc.detail.overtime_open_minutes) }) : "";
    // Holiday work alone is no overtime to settle.
    const settle = hours !== null && hours > 0 ? t("payrollRun.exceptions.overtimeSummary", { summary: base, hours: fmtNumber(hours) })
      : open && exc.detail.requires_itemization !== true ? "" : base;
    return [settle, open].filter(Boolean).join(" · ");
  }
  return base || exc.summary_ko;
}

/** What an exception of a run is about, and the reason it was answered with. */
export function ExceptionAbout({ exc }: { exc: PayrollException }) {
  const uninsured = exc.detail.pension_not_insured && pensionReason(exc.resolved_reason);
  const open = Object.entries(exc.detail.overtime_open_days ?? {});
  return (
    <>
      <div><ExceptionSummary exc={exc} /></div>
      {open.length > 0 && <div>{open.map(([day, minutes], i) => <Fragment key={day}>
        {i > 0 && " · "}<time dateTime={day}>{fmtDate(day, { weekday: "short" })}</time>{open.length > 1 && ` ${fmtMinutes(minutes)}`}
      </Fragment>)}</div>}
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
      {exc.resolved_reason && <div className="muted">{uninsured || exc.resolved_reason}</div>}
    </>
  );
}

function shiftTime(minutes: number) {
  return String(Math.floor(minutes / 60)).padStart(2, "0") + ":" + String(minutes % 60).padStart(2, "0");
}

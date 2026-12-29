// SPDX-License-Identifier: LicenseRef-Proprietary
import { Fragment, useEffect, useRef } from "react";
import { t } from "@console/i18n";
import { fmtDate, fmtMinutes, fmtMonth, fmtNumber } from "@console/i18n/format";
import type { PayrollException } from "../api";
import type { PayrollLineSummary } from "../domain/run-register";
import { Button } from "../../../ui/button/button";
import { daySpan, pensionReason } from "../present";

/** What the pay has for the overtime a question names; null where it names none. Undefined for no such hours, or an older server. */
const payNamed = ({ detail, overtime_pay_won }: PayrollException) =>
  typeof detail.overtime_hours === "number" && detail.overtime_hours > 0 ? overtime_pay_won : undefined;

/** What an exception of a run asks, in one line. */
export function ExceptionSummary({ exc }: { exc: PayrollException }) {
  const base = t(`payrollRun.exceptions.kind.${exc.kind}`);
  const { unlisted_days = [], awaited_days = [], uncounted_days = [] } = exc.detail;
  if (unlisted_days.length || awaited_days.length || uncounted_days.length) {
    return [
      ...unlisted_days.map((days) => t("payrollRun.exceptions.unlistedDays", { span: daySpan(days) })),
      ...awaited_days.map((days) =>
        t("payrollRun.exceptions.awaitedDays", { span: daySpan(days), group: days.pay_group ?? t("payrollRun.exceptions.anotherGroup") })),
      ...uncounted_days.map((days) => days.placed_from
        ? t("payrollRun.exceptions.beforePlaced", { span: daySpan(days), placed: fmtDate(days.placed_from) })
        : t(days.counted_in ? "payrollRun.exceptions.uncountedEarlier" : "payrollRun.exceptions.uncountedDays",
          { span: daySpan(days), hours: fmtMinutes(days.scheduled_minutes), month: fmtMonth(days.counted_in) })),
      ...exc.detail.no_pay_group ? [t("payrollRun.exceptions.noPayGroup")] : [],
    ].join(" · ");
  }
  if (exc.detail.hours_changed && exc.detail.entered_won != null) {
    return [...exc.detail.hours_changed.map(({ of, from, to }) => t("payrollRun.exceptions.hoursChanged",
      of === "DAYS" ? { of, from: fmtNumber(from), to: fmtNumber(to) } : { of, from: fmtMinutes(from), to: fmtMinutes(to) })),
      t("payrollRun.exceptions.payKept", { won: t("payroll.employee.won", { amount: fmtNumber(exc.detail.entered_won) }) })].join(" · ");
  }
  if (exc.detail.birth_date_missing) return t("payrollRun.exceptions.birthDateMissing");
  if (exc.detail.continues_won != null) return t("payrollRun.exceptions.pensionAfter60", { age: exc.detail.over_65 ? 65 : 60 });
  if (exc.detail.pension_not_insured) return t("payrollRun.exceptions.pensionNotInsured");
  const hours = typeof exc.detail.overtime_hours === "number" ? exc.detail.overtime_hours : null;
  if (exc.kind === "OVERTIME_ALLOWANCE") {
    const open = exc.detail.overtime_open_minutes ? t("payrollRun.exceptions.overtimeOpen", { hours: fmtMinutes(exc.detail.overtime_open_minutes) }) : "";
    // Holiday work alone is no overtime to settle.
    const settle = hours !== null && hours > 0 ? t("payrollRun.exceptions.overtimeSummary", { summary: base, hours: fmtNumber(hours) })
      : open && exc.detail.requires_itemization !== true ? "" : base;
    const won = payNamed(exc);
    const paid = won === undefined ? "" : won === null ? t("payrollRun.exceptions.overtimeNotInPay")
      : t("payrollRun.exceptions.overtimeInPay", { amount: t("payroll.employee.won", { amount: fmtNumber(won) }) });
    return [settle, paid, open].filter(Boolean).join(" · ");
  }
  return base || exc.summary_ko;
}

/** What an answer to typed hours of an earlier run confirms: the server can't tell which of the pay is for them. */
export function CarriedPay({ exc }: { exc: PayrollException }) {
  const holds = exc.carried_from_run_id && exc.status !== "HELD" ? exc.detail.declared_holds ?? [] : [];
  const months = new Set(holds.map(hold => hold.work_date.slice(0, 7)));
  return [...months].sort().map(month => <div key={month}>{t("payrollRun.exceptions.carriedPay", { month: fmtMonth(month),
    hours: fmtMinutes(holds.reduce((sum, hold) => sum + (hold.work_date.startsWith(month) ? hold.minutes : 0), 0)) })}</div>);
}

/** What an exception of a run is about, and the reason it was answered with; `line` where the register shows the person's, `onFind` to make it. */
export function ExceptionAbout({ exc, line, onFind }: { exc: PayrollException; line?: PayrollLineSummary; onFind?: () => void }) {
  const answer = exc.detail.birth_date_missing ? exc.status === "CONFIRMED" && t("payrollRun.exceptions.under60")
    : (exc.detail.pension_not_insured && pensionReason(exc.resolved_reason)) || exc.resolved_reason;
  const open = Object.entries(exc.detail.overtime_open_days ?? {});
  const pay = useRef<HTMLDivElement>(null);
  const sought = useRef(false);
  // The amount takes the place of the button that asked for it, and its focus.
  useEffect(() => {
    if (line && sought.current && document.activeElement === document.body) pay.current?.focus();
    if (line) sought.current = false;
  }, [line]);
  return (
    <>
      <div><ExceptionSummary exc={exc} /></div>
      {/* shortcut: the amount is read from the register's open page, where the question's own line does not name it. */}
      {exc.kind === "OVERTIME_ALLOWANCE" && !exc.carried_from_run_id && payNamed(exc) === undefined && <div ref={pay} tabIndex={-1}>{line ? t("payrollRun.exceptions.overtimePaid", {
        won: line.overtime_pay_won != null ? t("payroll.employee.won", { amount: fmtNumber(line.overtime_pay_won) })
          : t(line.gross_won == null ? "payroll.employee.notComputed" : "payslip.item.noAmount") })
        : <Button size="sm" variant="secondary" onClick={() => { sought.current = true; onFind?.(); }}>{t("payrollRun.exceptions.showOvertimePaid")}</Button>}</div>}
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
      {answer && <div className="muted">{answer}</div>}
      {exc.resolved_by_name && exc.resolved_at && <div className="muted">{exc.resolved_by_name}{" · "}<time dateTime={exc.resolved_at}>{fmtDate(exc.resolved_at)}</time></div>}
    </>
  );
}

function shiftTime(minutes: number) {
  return String(Math.floor(minutes / 60)).padStart(2, "0") + ":" + String(minutes % 60).padStart(2, "0");
}

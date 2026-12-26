import { ATTENDANCE_MONTH_STATE } from "../../../lib/labels";
import type { ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtMinutes } from "@console/i18n/format";
import type { components } from "@console/api/schema";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import type { AfterCloseFilter } from "../domain/month-console-summary";
import type { PageState } from "../domain/month-state";
import { monthStateText, payrollLockText } from "../present";
import s from "./records.module.css";

/**
 * A closed or reopened attendance month above the grid or the board. Closed is read-only and names the one way to
 * change it: the period unlock of the lock behind the close, opened on the period locks page. Reopened takes writes
 * until its unlock locks again, at the time shown. Any month, one still open under a payroll lock too, counts the days
 * clocked after a close for which pay may change, until a record holds them or HR keeps the one there is (`keep`), and
 * then those clocked as scheduled or recorded. The minutes that no pay holds are of all of these, and of the records HR kept. A count is a press that shows its days (`onFilter`).
 * How many minutes past the end are asked about is the company's own number, set once from here.
 */
export function MonthStateBanner({ state, month, days, summary, onFilter, keep }: {
  state: PageState;
  month: string;
  /** A person's days the unlock is for: its page leads back to them. */
  days?: { row: string; from: string; to: string };
  summary?: components["schemas"]["AttendanceMonthGridSummary"];
  onFilter?: (filter: AfterCloseFilter) => void;
  keep?: ReactNode;
}) {
  const { after_close_people: people = 0, after_close_days: owed = 0, after_close_as_scheduled_days: scheduled = 0, after_close_unpaid_minutes: unpaid = 0, after_close_payroll_lock: lock } = summary ?? {};
  const open = state.state === "OPEN";
  if (open && !owed && !scheduled && !unpaid) return keep ?? null;
  const { text, link, unlock } = open
    ? { text: lock && payrollLockText(lock, month), link: t("attendanceRecords.month.locks"), unlock: undefined }
    : monthStateText(state, month);
  const show = (filter: AfterCloseFilter, count: string) => <Button key={filter} variant="link" className={s.count} onClick={() => onFilter?.(filter)}>{count}</Button>;
  const parts = [
    owed > 0 && show("owed", t("attendanceClose.after.count", { people, days: owed })),
    text,
    scheduled > 0 && show("as_scheduled", t(owed > 0 ? "attendanceClose.after.countScheduled" : "attendanceClose.after.countAllScheduled", { days: scheduled })),
    unpaid > 0 && t("attendanceClose.after.unpaid", { time: fmtMinutes(unpaid) }),
  ].filter(Boolean);
  return (
    <Banner tone={owed > 0 || (!open && ATTENDANCE_MONTH_STATE.tone?.[state.state] === "warn") ? "warn" : "info"} actions={<>{keep}{owed > 0 && <Link to="/settings" search={{ section: "operations" }}>{t("attendanceClose.after.notice")}</Link>}<Link to="/people/period-locks" search={unlock ? { unlock, ...days } : {}}>{link}</Link></>}>
      <div>{parts.flatMap((part, i) => (i ? [" · ", part] : [part]))}</div>
    </Banner>
  );
}

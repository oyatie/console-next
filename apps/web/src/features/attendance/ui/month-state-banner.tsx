import { ATTENDANCE_MONTH_STATE } from "../../../lib/labels";
import type { ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import type { components } from "@console/api/schema";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import type { AfterCloseFilter } from "../api";
import type { PageState } from "../domain/month-state";
import { monthStateText, monthText } from "../present";

/**
 * A closed or reopened attendance month above the grid or the board. Closed is read-only and names the one way to
 * change it: the period unlock of the lock behind the close, opened on the period locks page. Reopened takes writes
 * until its unlock locks again, at the time shown. Any month, one still open under a payroll lock too, counts the days
 * clocked after a close for which pay may be due, until a record holds them or HR keeps the one there is (`keep`), and
 * then those clocked as scheduled. A count is a press that shows its days (`onFilter`).
 */
export function MonthStateBanner({ state, month, summary, onFilter, keep }: {
  state: PageState;
  month: string;
  summary?: components["schemas"]["AttendanceMonthGridSummary"];
  onFilter?: (filter: AfterCloseFilter) => void;
  keep?: ReactNode;
}) {
  const { after_close_people: people = 0, after_close_days: owed = 0, after_close_as_scheduled_days: scheduled = 0, after_close_payroll_locked: locked } = summary ?? {};
  const open = state.state === "OPEN";
  if (open && !owed && !scheduled) return keep ?? null;
  const { text, link, unlock } = open
    ? { text: locked && t("attendanceClose.after.payrollLocked", { month: monthText(month) }), link: t("attendanceRecords.month.locks"), unlock: undefined }
    : monthStateText(state, month);
  const show = (filter: AfterCloseFilter, count: string) => <Button key={filter} variant="link" onClick={() => onFilter?.(filter)}>{count}</Button>;
  const parts = [
    owed > 0 && show("owed", t("attendanceClose.after.count", { people, days: owed })),
    text && <span key="state">{text}</span>,
    scheduled > 0 && show("as_scheduled", t("attendanceClose.after.countScheduled", { days: scheduled })),
  ].filter(Boolean);
  return (
    <Banner tone={owed > 0 || (!open && ATTENDANCE_MONTH_STATE.tone?.[state.state] === "warn") ? "warn" : "info"} actions={<>{keep}<Link to="/people/period-locks" search={unlock ? { unlock } : {}}>{link}</Link></>}>
      {parts.length > 1 ? <p>{parts.flatMap((part, i) => (i ? [" · ", part] : [part]))}</p> : parts}
    </Banner>
  );
}

import { ATTENDANCE_MONTH_STATE } from "../../../lib/labels";
import { t } from "@console/i18n";
import { fmtMinutes } from "@console/i18n/format";
import type { components } from "@console/api/schema";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import type { ClockDifferenceFilter } from "../domain/month-console-summary";
import type { PageState } from "../domain/month-state";
import { payrollLockText } from "../present";
import s from "./records.module.css";
import { useMonthSaid, type Days } from "./use-month-said";

/**
 * A closed or reopened attendance month above the grid or the board. Closed is read-only and names the one way to
 * change it: the period unlock of the lock behind the close, opened on the period locks page. Reopened takes writes
 * until its unlock locks again, at the time shown. Without the right to the period locks a closed month names whom to ask. Any month, one still open under a payroll lock too, counts the days
 * clocked after a close for which pay may change, until a record holds them or HR keeps the one there is, and
 * then those clocked as scheduled or recorded. The minutes that no pay holds are of all of these, and of the records HR kept. An open month where none of them waits says nothing. A count is a press that shows its days (`onFilter`).
 */
export function MonthStateBanner({ state, month, days, summary, onFilter }: {
  state: PageState;
  month: string;
  /** A person's days the unlock is for: its page leads back to them. */
  days?: Days;
  summary?: components["schemas"]["AttendanceMonthGridSummary"];
  onFilter?: (filter: ClockDifferenceFilter) => void;
}) {
  const { clock_difference_people: people = 0, clock_difference_days: owed = 0, clock_difference_as_scheduled_days: scheduled = 0, clock_difference_unpaid_minutes: unpaid = 0, clock_difference_payroll_lock: lock } = summary ?? {};
  const open = state.state === "OPEN";
  const { text, action } = useMonthSaid(state, month, days);
  if (open && !owed && !scheduled) return null;
  const show = (filter: ClockDifferenceFilter, count: string) => <Button key={filter} variant="link" className={s.count} onClick={() => onFilter?.(filter)}>{count}</Button>;
  const parts = [
    owed > 0 && show("owed", t("attendanceClose.after.count", { people, days: owed })),
    open ? lock && payrollLockText(lock, month) : text,
    scheduled > 0 && show("as_scheduled", t(owed > 0 ? "attendanceClose.after.countScheduled" : "attendanceClose.after.countAllScheduled", { days: scheduled })),
    unpaid > 0 && t("attendanceClose.after.unpaid", { time: fmtMinutes(unpaid) }),
  ].filter(Boolean);
  return (
    <Banner tone={owed > 0 || (!open && ATTENDANCE_MONTH_STATE.tone?.[state.state] === "warn") ? "warn" : "info"} actions={action}>
      <div>{parts.flatMap((part, i) => (i ? [" · ", part] : [part]))}</div>
    </Banner>
  );
}

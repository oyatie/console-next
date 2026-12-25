import { ATTENDANCE_MONTH_STATE } from "../../../lib/labels";
import type { ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import type { components } from "@console/api/schema";
import { Banner } from "../../../ui/banner/banner";
import type { PageState } from "../domain/month-state";
import { monthStateText } from "../present";

/**
 * A closed or reopened attendance month above the grid or the board. Closed is read-only and names the one way to
 * change it: the period unlock of the lock behind the close, opened on the period locks page. Reopened takes writes
 * until its unlock locks again, at the time shown. Either counts the days clocked after the close for which pay may be
 * due, until a record holds them or HR keeps the one there is (`keep`), and then those clocked as scheduled.
 */
export function MonthStateBanner({ state, month, summary, keep }: { state: PageState; month: string; summary?: components["schemas"]["AttendanceMonthGridSummary"]; keep?: ReactNode }) {
  if (state.state === "OPEN") return keep ?? null;
  const { text, link, unlock } = monthStateText(state, month);
  const late = summary?.after_close_people ? t("attendanceClose.after.count", { people: summary.after_close_people, days: summary.after_close_days ?? 0 }) : undefined;
  const quiet = summary?.after_close_as_scheduled_days ? t("attendanceClose.after.countScheduled", { days: summary.after_close_as_scheduled_days }) : undefined;
  return (
    <Banner tone={late || ATTENDANCE_MONTH_STATE.tone?.[state.state] === "warn" ? "warn" : "info"} actions={<>{keep}<Link to="/people/period-locks" search={unlock ? { unlock } : {}}>{link}</Link></>}>
      {[late, text, quiet].filter(Boolean).join(" · ")}
    </Banner>
  );
}

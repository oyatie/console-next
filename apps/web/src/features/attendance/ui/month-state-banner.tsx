import { ATTENDANCE_MONTH_STATE } from "../../../lib/labels";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import type { components } from "@console/api/schema";
import { Banner } from "../../../ui/banner/banner";
import type { PageState } from "../domain/month-state";
import { monthStateText } from "../present";

/**
 * A closed or reopened attendance month above the grid or the board. Closed is read-only and names the one way to
 * change it: the period unlock of the lock behind the close, opened on the period locks page. Reopened takes writes
 * until its unlock locks again, at the time shown. Either names who clocked after the close, until a record holds those days.
 */
export function MonthStateBanner({ state, month, summary }: { state: PageState; month: string; summary?: components["schemas"]["AttendanceMonthGridSummary"] }) {
  if (state.state === "OPEN") return null;
  const { text, link, unlock } = monthStateText(state, month);
  const late = summary?.after_close_people ? t("attendanceClose.after.count", { people: summary.after_close_people, days: summary.after_close_days ?? 0 }) : undefined;
  return (
    <Banner tone={late || ATTENDANCE_MONTH_STATE.tone?.[state.state] === "warn" ? "warn" : "info"} actions={<Link to="/people/period-locks" search={unlock ? { unlock } : {}}>{link}</Link>}>
      {[late, text].filter(Boolean).join(" · ")}
    </Banner>
  );
}

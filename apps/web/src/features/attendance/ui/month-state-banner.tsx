import { ATTENDANCE_MONTH_STATE } from "../../../lib/labels";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { Banner } from "../../../ui/banner/banner";
import type { PageState } from "../domain/month-state";
import { monthStateText, monthText } from "../present";
import { useMayLock } from "./use-may-lock";

/**
 * A closed or reopened attendance month above the grid or the board. Closed is read-only and names the one way to
 * change it: the period unlock of the lock behind the close, opened on the period locks page. Reopened takes writes
 * until its unlock locks again, at the time shown. Without the right to the period locks a closed month names whom to ask.
 */
export function MonthStateBanner({ state, month, days }: { state: PageState; month: string; /** A person's days the unlock is for: its page leads back to them. */ days?: { row: string; from: string; to: string } }) {
  const mayLock = useMayLock();
  if (state.state === "OPEN") return null;
  const { text, link, unlock } = monthStateText(state, month);
  return (
    <Banner tone={ATTENDANCE_MONTH_STATE.tone?.[state.state] === "warn" ? "warn" : "info"} actions={mayLock && <Link to="/people/period-locks" search={unlock ? { unlock, ...days } : {}}>{link}</Link>}>
      {mayLock === false && state.state === "CLOSED" ? [t("attendanceRecords.card.closed", { month: monthText(month) }), t("attendanceClose.askLocks")].join(" · ") : text}
    </Banner>
  );
}

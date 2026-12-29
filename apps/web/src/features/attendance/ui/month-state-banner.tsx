import { ATTENDANCE_MONTH_STATE } from "../../../lib/labels";
import { Banner } from "../../../ui/banner/banner";
import type { PageState } from "../domain/month-state";
import { useMonthSaid, type Days } from "./use-month-said";

/**
 * A closed or reopened attendance month above the grid or the board. Closed is read-only and names the one way to
 * change it: the period unlock of the lock behind the close, opened on the period locks page. Reopened takes writes
 * until its unlock locks again, at the time shown. Without the right to the period locks a closed month names whom to ask.
 */
export function MonthStateBanner({ state, month, days }: { state: PageState; month: string; /** A person's days the unlock is for: its page leads back to them. */ days?: Days }) {
  const { text, action } = useMonthSaid(state, month, days);
  if (state.state === "OPEN") return null;
  return <Banner tone={ATTENDANCE_MONTH_STATE.tone?.[state.state] === "warn" ? "warn" : "info"} actions={action}>{text}</Banner>;
}

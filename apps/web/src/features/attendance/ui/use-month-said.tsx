// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import type { PageState } from "../domain/month-state";
import { monthStateText, monthText } from "../present";
import { useMayLock } from "./use-may-lock";

export type Days = { row: string; from: string; to: string };

/** What a closed or reopened month says, and the way on from it. */
export function useMonthSaid(state: PageState, month: string, days?: Days) {
  const mayLock = useMayLock();
  const { text, link, unlock } = monthStateText(state, month);
  return {
    text: mayLock === false && state.state === "CLOSED" ? [t("attendanceRecords.card.closed", { month: monthText(month) }), t("attendanceClose.askLocks")].join(" · ") : text,
    action: mayLock && <Link to="/people/period-locks" search={unlock ? { unlock, ...days } : {}}>{link}</Link>,
  };
}

// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect } from "react";
import { getRouteApi } from "@tanstack/react-router";
import { todayKst } from "../../../lib/pure/today";
import { addDays, shiftMonth } from "../../../ui/date/days";

const route = getRouteApi("/app/attendance");
const KEY = "console.attendanceMonth";

const stored = () => {
  try { return sessionStorage.getItem(KEY) ?? undefined; } catch { return undefined; }
};
/** False without storage: the menu then opens this month, as on a first visit. */
const remember = (month: string) => {
  try { sessionStorage.setItem(KEY, month); return true; } catch { return false; }
};

/** The month the address names, else the one last opened in this browser tab: the menu's own link names none. */
function useLastMonth(): string | undefined {
  const { month, date } = route.useSearch();
  const named = month ?? date?.slice(0, 7);
  useEffect(() => { if (named) remember(named); }, [named]);
  return named ?? stored();
}

export const useShownMonth = () => useLastMonth() ?? todayKst().slice(0, 7);

/**
 * The day a day's or a week's page opens on: `usual` in the month under way, else the last one of the month last used.
 * `week` steps back to the last week that lies whole in it, whatever day weeks start on.
 */
export function useShownDate(usual: string, week = false): string {
  const { date } = route.useSearch();
  const month = useLastMonth();
  if (date) return date;
  if (!month || month === usual.slice(0, 7) || month === todayKst().slice(0, 7)) return usual;
  return addDays(`${shiftMonth(month, 1)}-01`, week ? -7 : -1);
}

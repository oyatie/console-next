// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect } from "react";
import { getRouteApi, useLocation } from "@tanstack/react-router";
import { todayKst } from "../../../lib/pure/today";
import { addDays, shiftMonth } from "../../../ui/date/days";

const route = getRouteApi("/app/attendance");
const KEY = "console.attendanceMonth";

const thisMonth = () => todayKst().slice(0, 7);

const stored = () => {
  try { return sessionStorage.getItem(KEY) ?? undefined; } catch { return undefined; }
};
/** The month under way is where the menu opens anyway, also once the next one has begun. False without storage, as on a first visit. */
const remember = (month: string) => {
  try { if (month === thisMonth()) sessionStorage.removeItem(KEY); else sessionStorage.setItem(KEY, month); return true; } catch { return false; }
};

/** Has the next address without a period open on `month`. */
const useRemembered = (month?: string) => useEffect(() => { if (month) remember(month); }, [month]);

/** What each entry of the browser's history showed whose address names no period. shortcut: a reload empties it, and going back then opens the month last used; keep it in the entry itself if anybody meets that. */
const shownAt = new Map<string, string>();

/** The period named, else what this very entry showed before, so that going back shows it again, else `otherwise`. */
function useKept(kind: string, named: string | undefined, otherwise: string): string {
  const entry = `${kind} ${useLocation({ select: (l) => l.state["__TSR_key"] })}`;
  const shown = named ?? shownAt.get(entry) ?? otherwise;
  // A moment after the entry has changed the address is still the one left.
  useEffect(() => { if (!named) shownAt.set(entry, shown); }, [entry, named, shown]);
  useRemembered(shown.slice(0, 7));
  return shown;
}

const monthNamed = ({ month, date }: { month?: string; date?: string }) => month ?? date?.slice(0, 7);

/** On a page of one day: the others open on its month. */
export const useMonthOfDay = () => useRemembered(monthNamed(route.useSearch()));

/** The month the address names, else the one last opened in this browser tab: the menu's own link names none. */
export const useShownMonth = () => useKept("month", monthNamed(route.useSearch()), stored() ?? thisMonth());

/** The day a week's page opens on: `usual` in the month under way, else one in the last week that lies whole in the month last used, whatever day weeks start on. */
export function useShownDate(usual: string): string {
  const search = route.useSearch();
  const month = monthNamed(search) ?? stored() ?? thisMonth();
  const usually = month === usual.slice(0, 7) || month === thisMonth();
  // A day kept under another month than the one the address names is not this entry's.
  return useKept(`date ${search.month ?? ""}`, search.date, usually ? usual : addDays(`${shiftMonth(month, 1)}-01`, -7));
}

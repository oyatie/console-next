// SPDX-License-Identifier: LicenseRef-Proprietary
import { useLayoutEffect } from "react";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { Count } from "../../../ui/count/count";
import { TabCount, TabNav } from "../../../ui/tabs/tabs";
import { tabClass } from "../../../ui/tabs/tab-class";
import { CHANGE_VIEWS, type ChangeView } from "../api";
import css from "./org-change.module.css";

type Lane = ChangeView | "history";

/** The lane that had the focus as its row was taken away, until the row drawn in the same step has it back. */
let left: string | undefined;

/** One lane per saved view with the server's count, and the history beside them. Each view keeps the date range. */
export function OrgChangeLanes({ view, routed, totals, failed, redrafts, redraftsFailed, keep }: {
  view: Lane;
  routed: boolean;
  totals?: Record<ChangeView, number>;
  failed: boolean;
  redrafts: number | undefined;
  redraftsFailed?: boolean;
  /** What a lane keeps of the page's address. */
  keep?: { effective_from?: string; effective_to?: string; as_of?: string; known_at?: string };
}) {
  // The history is a screen of its own: the lanes are drawn anew for it, and again when its code arrives. The keyboard stays on its lane.
  useLayoutEffect(() => {
    if (left) document.getElementById(left)?.focus({ preventScroll: true });
    return () => {
      const held = document.activeElement?.id;
      if (!held?.startsWith("org-lane-")) return;
      left = held;
      queueMicrotask(() => { left = undefined; });
    };
  }, []);
  // The history has no effective dates to keep a range for.
  const kept = (id: Lane) => (id === "history" ? { as_of: keep?.as_of, known_at: keep?.known_at } : keep);
  const lane = (id: Lane, label: React.ReactNode) => <Link
    key={id} id={`org-lane-${id}`} to="/org" search={{ ...kept(id), tab: "changes", filter: id === "open" ? undefined : id }} activeOptions={{ exact: true, includeSearch: true }}
    className={id === "history" ? `${tabClass} ${css.history}` : tabClass} aria-current={view === id ? "page" : undefined} replace resetScroll={false}
  >{label}</Link>;
  return <TabNav label={t("orgChange.list.views")} overflow="scroll">
    {(Object.keys(CHANGE_VIEWS) as ChangeView[]).filter(v => routed || v !== "approval").map(v => {
      const total = totals?.[v];
      const extra = v === "open" ? redrafts : 0;
      const name = t(`orgChange.list.view.${v === "closed" && !routed ? "cancelled" : v}`);
      return lane(v, <>{name}{failed || (v === "open" && redraftsFailed)
        ? <Count n={undefined} failed={t("orgChange.list.countFailed")} />
        : <TabCount>{total === undefined || extra === undefined ? undefined : total + extra}</TabCount>}</>);
    })}
    {lane("history", t("orgChange.list.view.history"))}
  </TabNav>;
}

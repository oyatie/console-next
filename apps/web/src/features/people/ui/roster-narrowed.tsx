// SPDX-License-Identifier: LicenseRef-Proprietary
import { Users, X } from "lucide-react";
import { t } from "@console/i18n";
import { focusSoon } from "../../../lib/react/announce";
import { EMPLOYMENT_TYPE, label } from "../../../lib/labels";
import { Button } from "../../../ui/button/button";
import { pathTo, type Place, type placesNamed } from "../domain/places";
import type { Review, StatusView } from "../domain/roster";
import type { Hired } from "./roster-hired-filter";
import type { useRosterScreen } from "./use-roster-screen";
import s from "./roster.module.css";

type Screen = Pick<ReturnType<typeof useRosterScreen>, "unit" | "ids" | "status" | "review" | "inProbation" | "addressMissing" | "empTypes" | "activeChosung" | "soonDays" | "setFilter" | "setEmpTypes" | "setActiveChosung"> & { hired: Hired };
type Narrowing = { id: string; name: string; remove: () => void };

// The days as the column writes them.
const hiredText = ({ from = "", to = "" }: Screen["hired"]) =>
  from && to ? t("people.hired.between", { from, to }) : from ? t("people.hired.since", { from }) : t("people.hired.until", { to });
const statusText = (status: Exclude<StatusView, "current">) =>
  status === "all" ? t("people.narrowed.withExited") : status === "EXITED" ? t("people.stat.exited") : status === "PRE_HIRE" ? t("people.stat.preHire") : t(`roster.status.${status}`);
// In the words of the control that set it.
const reviewText = (review: Review, days: number | undefined) =>
  review === "register" ? t("people.rail.missingAny") : review === "contractSoon" ? t("people.rail.contractEnding") : t(`roster.review.${review}`, { days: days ?? "—" });

/** Everything but the typed name that decides who the list shows, each with the way to drop it. */
export function narrowings(f: Screen & { places: readonly Place[] }): Narrowing[] {
  const out: Narrowing[] = [];
  const add = (on: unknown, id: string, name: () => string, remove: () => void) => void (on && out.push({ id, name: name(), remove }));
  add(f.unit, "unit", () => pathTo(f.places, f.unit).at(-1)?.name ?? t("people.rail.org"), () => f.setFilter({ unit: null }));
  add(f.ids.length, "ids", () => t("people.narrowed.picked", { count: f.ids.length }), () => f.setFilter({ ids: null }));
  const { status } = f;
  if (status !== "current") add(true, "status", () => statusText(status), () => f.setFilter({ status: "current" }));
  for (const r of f.review) add(true, r, () => reviewText(r, f.soonDays), () => f.setFilter({ review: f.review.filter(x => x !== r) }));
  add(f.inProbation, "probation", () => t("people.rail.inProbation"), () => f.setFilter({ inProbation: false }));
  add(f.addressMissing, "address", () => t("people.rail.addressMissing"), () => f.setFilter({ addressMissing: false }));
  for (const type of f.empTypes) add(true, type, () => label(EMPLOYMENT_TYPE, type), () => f.setEmpTypes(now => new Set([...now].filter(x => x !== type))));
  add(f.hired.from || f.hired.to, "hired", () => hiredText(f.hired), () => f.setFilter({ hired: {} }));
  add(f.activeChosung, "letter", () => `${t("people.index.label")} ${f.activeChosung}`, () => f.setActiveChosung(null));
  return out;
}

/** Beside the search: the places the typed name also fits, then what narrows the list. */
export function RosterNarrowed({ offers, onPlace, chips }: { offers: ReturnType<typeof placesNamed>; onPlace: (unit: string) => void; chips: readonly Narrowing[] }) {
  if (!offers.length && !chips.length) return null;
  // The pressed button leaves with its press: the page's heading takes focus, as after a reset.
  const press = (act: () => void) => () => (act(), focusSoon("people-title"));
  return (
    <div className={s.narrowed}>
      {offers.map(p => (
        <Button key={p.id} size="sm" onClick={press(() => onPlace(p.id))}>
          <Users size={13} aria-hidden="true" />
          <bdi className={s.narrowedName} title={p.label}>{p.label}</bdi>
          <bdi className="num">{t("common.headcount", { count: p.count ?? 0 })}</bdi>
        </Button>
      ))}
      {chips.map(c => (
        <Button key={c.id} size="sm" className="btn--chip" aria-label={t("people.narrowed.remove", { name: c.name })} onClick={press(c.remove)}>
          <bdi className={s.narrowedName} title={c.name}>{c.name}</bdi>
          <X size={12} aria-hidden="true" />
        </Button>
      ))}
    </div>
  );
}

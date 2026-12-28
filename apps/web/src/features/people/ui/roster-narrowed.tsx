// SPDX-License-Identifier: LicenseRef-Proprietary
import { Users, X } from "lucide-react";
import { t } from "@console/i18n";
import { focusSoon } from "../../../lib/react/announce";
import { Button } from "../../../ui/button/button";
import type { placesNamed } from "../domain/places";
import type { Narrowing } from "./narrowings";
import s from "./roster.module.css";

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

// SPDX-License-Identifier: LicenseRef-Proprietary
import { Users } from "lucide-react";
import { t } from "@console/i18n";
import { focusSoon } from "../../../lib/react/announce";
import { Button } from "../../../ui/button/button";
import { TagGroup } from "../../../ui/tag-group/tag-group";
import type { placesNamed } from "../domain/places";
import type { Narrowing } from "./narrowings";
import s from "./roster.module.css";

/**
 * Beside the search: the places the typed name also fits, then what narrows the list. `unread`: the chosen place has no
 * name yet, so the row keeps its room and shows once it has.
 */
export function RosterNarrowed({ unread, offers, onPlace, chips }: { unread: boolean; offers: ReturnType<typeof placesNamed>; onPlace: (unit: string) => void; chips: readonly Narrowing[] }) {
  if (!offers.length && !chips.length) return null;
  // The pressed button leaves with its press: the page's heading takes focus, as after a reset.
  const place = (unit: string) => (onPlace(unit), focusSoon("people-title"));
  const remove = (id: string) => (chips.find(c => c.id === id)?.remove(), chips.length === 1 && focusSoon("people-title"));
  return (
    <div className={s.narrowed} data-narrowed="" data-unread={unread || undefined}>
      {offers.map(p => (
        <Button key={p.id} size="sm" onClick={() => place(p.id)}>
          <Users size={13} aria-hidden="true" />
          <bdi className={s.narrowedName} title={p.label}>{p.label}</bdi>
          <bdi className="num">{t("common.headcount", { count: p.count ?? 0 })}</bdi>
        </Button>
      ))}
      {chips.length > 0 && (
        <TagGroup
          aria-label={t("people.filter.label")}
          items={chips.map(c => ({ id: c.id, textValue: c.name, label: <bdi className={s.narrowedName} title={c.name}>{c.name}</bdi> }))}
          onRemove={remove}
          removeLabel={name => t("people.narrowed.remove", { name })}
        />
      )}
    </div>
  );
}

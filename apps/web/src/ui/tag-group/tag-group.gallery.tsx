// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { tg } from "@console/i18n/gallery";
import { TagGroup, type TagItem } from "./tag-group";

export const order = 156;

const INITIAL_REMOVABLE: readonly TagItem[] = [
  { id: "hr", label: tg("sample.dept"), tone: "outline" },
  { id: "team", label: tg("sample.team"), tone: "accent" },
  { id: "site", label: tg("sample.site"), tone: "ok" },
];

const SELECTABLE_ITEMS: readonly TagItem[] = [
  { id: "active", label: tg("facts.active") },
  { id: "leave", label: tg("facts.leave"), tone: "warn" },
  { id: "joining", label: tg("facts.joining"), tone: "info" },
  { id: "locked", label: tg("legend.gone"), disabled: true },
];

/** Removable and toggleable tag groups with keyboard navigation. */
export default function TagGroupGallery() {
  const [removable, setRemovable] = useState<readonly TagItem[]>(INITIAL_REMOVABLE);
  const [selected, setSelected] = useState<string[]>(["active"]);

  return (
    <section className="card gallery__section">
      <h2 className="toolbar__title">{tg("section.chips")}</h2>
      <div className="stack">
        <TagGroup
          label={tg("col.unit")}
          items={removable}
          onRemove={(id) => setRemovable((current) => current.filter((item) => item.id !== id))}
          empty={tg("empty.title")}
        />
        <TagGroup
          label={tg("col.status")}
          items={SELECTABLE_ITEMS}
          selectionMode="multiple"
          selectedIds={selected}
          onSelectionChange={setSelected}
        />
      </div>
    </section>
  );
}

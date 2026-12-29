// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { get, joinLate } from "../../../lib/query";
import { entityName } from "../../../reference/entity/domain/names";
import { entitiesRef } from "../../../reference/entity/api/reads";
import type { SelectOption } from "../../../ui/select/select-field";
import type { SettingEntry } from "../domain/catalog";

/** Where a setting can be set, and what a place is called by its id: a closed one keeps its name and is not offered,
 *  nor is the unit that stands for a workplace or for the whole company: each of these is offered as itself. */
export function useSettingScopes(enabled = true) {
  const entities = useQuery({ ...entitiesRef, retry: false, enabled: joinLate(enabled) });
  const orgUnits = useQuery({ ...get("/api/v1/org-units"), retry: false, enabled: joinLate(enabled) });
  const places = [
    ...(entities.data?.items ?? []).flatMap((entity) => {
      const name = entityName(entity) || entity.id;
      return [
        { id: entity.id, label: `${name} (${t("enum.orgChangeTarget.ENTITY")})`, offered: true },
        ...entity.workplaces.map((wp) => ({ id: wp.id, label: `${name} › ${wp.current?.name ?? wp.id}`, offered: !wp.closed_on })),
      ];
    }),
    ...(orgUnits.data?.items ?? []).map((unit) => ({ id: unit.id, label: unit.name, offered: unit.status === "ACTIVE" && (unit.kind === "DEPARTMENT" || unit.kind === "TEAM") })),
  ];
  const options: SelectOption[] = [
    { id: "tenant", label: t("settingsHub.workplace.tenantScope") },
    ...places.filter((place) => place.offered).map(({ id, label }) => ({ id, label })),
  ];
  /** Never the whole company for an id nobody here can name. */
  const nameOf = (id: string | null, entry?: SettingEntry) => {
    if (!id) return t("settingsHub.workplace.tenantScope");
    const layer = entry?.chain.find((link) => link.scope_entity_id === id)?.layer;
    return places.find((place) => place.id === id)?.label ?? (layer ? t(`settingsHub.layer.${layer}`) : t("settingsHub.workplace.oneScope"));
  };
  return { options, nameOf };
}

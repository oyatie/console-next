// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";

type S = components["schemas"];
type Unit = Pick<S["OrgUnitHead"], "id" | "name" | "kind" | "parentId">;

/** A unit's department names from below its workplace down to itself; empty for the workplace's own unit. */
export function departmentPath(units: readonly Unit[], id: string | null | undefined): string[] {
  const names: string[] = [];
  for (let next = id; next; ) {
    const unit = units.find((u) => u.id === next);
    if (unit?.kind !== "DEPARTMENT") break;
    names.unshift(unit.name);
    next = unit.parentId;
  }
  return names;
}

/**
 * The names a person's own two answers (the record, the placements) carry for their place, so that the record waits for
 * no whole list. `needs` says which list still has to answer: an older server sends no names, and a name the reader's
 * lists withhold is not sent either.
 */
export function answeredPlace(d: S["EmployeeDetail"], placements: readonly S["EmploymentAssignment"][] | undefined) {
  const { legal_entity_id: entityId, workplace_id: workplaceId, org_unit_id: unitId } = d.employee;
  const entity = placements?.find((a) => a.legal_entity_id === entityId && a.legal_entity_names)?.legal_entity_names;
  const workplace = placements?.find((a) => a.workplace_id === workplaceId && a.workplace_name)?.workplace_name;
  return {
    entity,
    workplace,
    path: d.org_unit_path,
    needs: { entities: Boolean((entityId && !entity) || (workplaceId && !workplace)), units: Boolean(unitId && !d.org_unit_path) },
  };
}

import { useQuery } from "@tanstack/react-query";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { entitiesRef, orgStructureRef } from "../../../reference/entity/api";
import { entityName } from "../../../reference/entity/domain/names";
import { unitsQuery } from "../../../reference/org/api";
import { placeOptions } from "../domain/register-place";

type Employee = components["schemas"]["Employee"];

/**
 * Where a transfer can move the employee (spec E5-transfer): only places that can take them — open units of their own
 * legal entity, not the current one. Other legal entities are not listed: a change of legal entity is a group transfer
 * (decisions #30). `keep` is a unit listed even though it is the current one (a transfer into it being corrected).
 */
export function useTransferOptions(employee: Employee, keep: string | null = null) {
  const units = useQuery(unitsQuery).data?.items ?? [];
  const entities = useQuery(entitiesRef).data?.items ?? [];
  const roots = useQuery({ ...orgStructureRef, retry: false }).data?.entities ?? [];
  const places = placeOptions(units, roots, entities, null).filter((o) => o.unit.id !== employee.org_unit_id || o.unit.id === keep);
  const own = entityName(entities.find((e) => e.id === employee.legal_entity_id));
  // The list holds only the person's own legal entity, so an empty search says so (and where a move out of it goes).
  const empty = own ? t("groupTransfer.onlyOwnEntity", { entity: own }) : undefined;
  return { units, options: places.filter((o) => !employee.legal_entity_id || !o.entityId || o.entityId === employee.legal_entity_id), workplaces: entities.flatMap((e) => e.workplaces), empty };
}

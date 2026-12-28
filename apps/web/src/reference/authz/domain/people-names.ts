// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";
import { enforcedRows, type AccessRequirement } from "./access";
import { operationAccess } from "./operation-access";

/** The lines that name the people they are about: name, number and place, nothing else of the record. */
export const peopleNamesAccess = operationAccess["GET /api/v1/employees/names"];
/** The People page: the directory, or for a holder of those lines the people their work is about. */
export const peopleAccess = { destinations: [operationAccess["GET /api/v1/employees"], ...peopleNamesAccess.destinations] } as const satisfies AccessRequirement;

/** Whether those lines name people at a place the reader's directory does not cover. */
export function namesBeyondDirectory(access: components["schemas"]["AccessEffective"]) {
  if (access.is_ops) return false;
  const directory = enforcedRows(access, "hr_basic", "view").map((e) => e.scope);
  return peopleNamesAccess.destinations
    .flatMap((n) => enforcedRows(access, n.domain, n.level))
    .some(({ scope }) => !directory.some((d) => d.kind === "TENANT" || (d.node_id === scope.node_id && d.include_descendants)));
}

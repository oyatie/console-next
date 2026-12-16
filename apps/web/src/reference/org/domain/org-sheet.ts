// SPDX-License-Identifier: LicenseRef-Proprietary
// The org sheet: the console's own download of the chart, one row per legal entity, workplace and department, in the
// columns the org sheet import reads back as it is. Pure.
import type { LegalEntity, OrgStructure, OrgStructureNode } from "@console/api/pending";
import { primaryCertificate } from "../../entity/domain/names";

export const ORG_SHEET_COLUMNS = ["level", "entity", "brn", "site", "dept", "code", "head", "people"] as const;

/** Each row carries its legal entity's registration number, where known, so the import tells it by that number. */
export function orgSheetRows(structure: OrgStructure, entities: readonly LegalEntity[], level: (node: OrgStructureNode) => string): (string | number)[][] {
  const byId = new Map(entities.map((e) => [e.id, e]));
  const rows: (string | number)[][] = [];
  const walk = (node: OrgStructureNode, entity: { name: string; brn: string }, site: string, departments: readonly string[]) => {
    const record = byId.get(node.id);
    if (node.kind === "LEGAL_ENTITY") entity = { name: node.name, brn: (record && primaryCertificate(record)?.brn?.value) ?? "" };
    if (node.kind === "WORKPLACE" || node.kind === "SITE") site = node.name;
    if (node.kind === "DEPARTMENT") departments = [...departments, node.name];
    rows.push([level(node), entity.name, entity.brn, site, departments.join(" > "), node.kind === "DEPARTMENT" ? node.code ?? "" : "",
      node.kind === "LEGAL_ENTITY" ? record?.current?.representatives?.[0] ?? "" : node.kind === "DEPARTMENT" ? node.head?.name ?? "" : "", node.headcount]);
    node.children.forEach((child) => walk(child, entity, site, departments));
  };
  structure.entities.forEach((node) => walk(node, { name: "", brn: "" }, "", []));
  return rows;
}

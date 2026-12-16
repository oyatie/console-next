// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import type { OrgStructureNodeServed as Node } from "@console/api/pending";
import { loadCatalog, t } from "@console/i18n";
import { readDelimited } from "../lib/sheet-file";
import { SHEET_COLUMNS, setupSheet } from "../features/onboarding/domain/sheet";
import { guessColumns, readRows } from "../features/org-bulk/domain/columns";
import { importPlan } from "../features/org-bulk/domain/import-plan";
import { entityValues, rowEntity, workplaceValues } from "../features/org-bulk/domain/values";

beforeAll(() => loadCatalog("ko"));
const node = (kind: Node["kind"], id: string, name: string, children: Node[] = []): Node => ({ kind, id, name, headcount: 0, direct_headcount: 0, dispatched_headcount: 0, chips: [], children });
const level = (n: { kind: string }) => t(`structure.level.${n.kind === "LEGAL_ENTITY" ? "entity" : n.kind === "DEPARTMENT" ? "dept" : "site"}`);

// Two features meet here: the download is Home's, the import is the org sheet's. The download as Home writes it (its
// own header and level words), read back by the org sheet import with a nested department added in the same layout:
// nothing refused, the new department planned under its parent.
test("the org sheet the console downloads re-imports as it is, with a nested department added in its own layout", () => {
  const tree = [node("LEGAL_ENTITY", "E9", "Demo Co.", [node("WORKPLACE", "W9", "Head Office", [node("DEPARTMENT", "D9", "Sales HQ", [node("DEPARTMENT", "D10", "Sales 1")])])])];
  const csv = setupSheet({ tenant_name: "Demo", phase: "SETUP", entities: tree, unplaced: [] }, [], SHEET_COLUMNS.map((key) => t(`structureChart.sheet.${key}`)), level);
  const rows = readDelimited(csv.slice(1));
  rows.push([level({ kind: "DEPARTMENT" }), "Demo Co.", "Head Office", "Sales HQ > Sales 3", "", "", "0"]);
  const read = readRows(rows, 0, guessColumns(rows[0]!));
  const eItems = entityValues(read, tree);
  // The person links the file's legal entity to the one on file, as the values step asks.
  const picks = Object.fromEntries(eItems.map((i) => [i.key, { to: "id", id: "E9" } as const]));
  const plan = importPlan(read, tree, [...eItems, ...workplaceValues(read, tree, (r) => rowEntity(r, tree, picks, eItems))], picks);
  expect(plan.errors).toEqual([]);
  expect(plan.byEntity.flatMap((b) => b.rows.map((r) => r.name))).toContain("Sales 3");
});

// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import type { components } from "@console/api/schema";
import { loadCatalog } from "@console/i18n";
import { useTransferOptions } from "./use-transfer-options";

const entity = { id: "entity-1", current: { name: "Synthetic Holdings" }, workplaces: [] };
vi.mock("@tanstack/react-query", () => ({
  useQuery: (q: { queryKey: readonly unknown[] }) => ({ data: JSON.stringify(q.queryKey).includes("legal-entities") ? { items: [entity] } : { items: [], entities: [] } }),
}));
beforeAll(() => loadCatalog("en"));

test("the transfer picker's empty list says only the person's own legal entity is offered", () => {
  const employee = { legal_entity_id: "entity-1", org_unit_id: "unit-1" } as components["schemas"]["Employee"];
  expect(useTransferOptions(employee).empty).toBe("Nothing matches · only places in Synthetic Holdings are offered; another legal entity is a group transfer");
  expect(useTransferOptions({ ...employee, legal_entity_id: null }).empty).toBeUndefined();
});

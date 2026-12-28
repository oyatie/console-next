// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test } from "vitest";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import { get } from "../../../lib/query";
import { unitEndQuery } from "../../../reference/org/api";
import { UnitEdit } from "../../../reference/org/ui/use-unit-edit";
import { DissolvedDeptPanel } from "./dissolved-dept-panel";

beforeAll(() => loadCatalog("en"));

const parentUnit: components["schemas"]["OrgUnitHead"] = {
  id: "00000000-0000-0000-0000-000000000001",
  kind: "SITE",
  name: "Seoul HQ",
  parentId: null,
  status: "ACTIVE",
  effectiveFrom: "2026-01-01",
  headcount: 10,
  updatedAt: "2026-12-01T00:00:00Z",
};

const dissolvedUnit: components["schemas"]["OrgUnitHead"] = {
  id: "00000000-0000-0000-0000-000000000002",
  kind: "DEPARTMENT",
  name: "Operations Ops",
  parentId: parentUnit.id,
  status: "DISSOLVED",
  effectiveFrom: "2026-12-01",
  headcount: 0,
  updatedAt: "2026-12-02T00:00:00Z",
};

// What the server answers for a department that was dissolved.
const ended = { allowed: false, refusal: "org_unit_not_found" };
const answers = (client: QueryClient, can_manage: boolean) => client.fetchQuery({
  ...unitEndQuery(dissolvedUnit.id),
  queryFn: async () => ({
    org_unit_id: dissolvedUnit.id, name: dissolvedUnit.name, version: 3, phase: "OPERATING" as const,
    delete: ended, dissolve: ended, members: 0, people_ever: 1, units: 0, can_manage,
  }),
});

test("DissolvedDeptPanel exposes undo-dissolve button when editable and hides it when read-only", async () => {
  const client = new QueryClient();
  await client.fetchQuery({
    ...get("/api/v1/org-units/{id}", { params: { path: { id: dissolvedUnit.id } } }),
    queryFn: async () => ({
      ...dissolvedUnit,
      revisions: [{
        version: 3,
        effectiveFrom: "2026-12-02",
        status: "DISSOLVED" as const,
        name: "Operations Ops",
        parentId: parentUnit.id,
        code: "OPS-1",
        headEmployeeId: null,
        headName: null,
        mergedInto: null,
        actorId: "00000000-0000-0000-0000-000000000099",
        actorName: "HR Admin",
        createdAt: "2026-12-02T09:00:00Z",
      }],
    }),
  });
  const panel = () => renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <UnitEdit value={true}>
        <DissolvedDeptPanel unit={dissolvedUnit} units={[parentUnit, dissolvedUnit]} setup={false} onClose={() => {}} />
      </UnitEdit>
    </QueryClientProvider>,
  );
  // Nothing is offered before the server has answered.
  expect(panel()).not.toContain('id="act-dept-reactivate"');
  await answers(client, true);
  const editableHtml = renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <UnitEdit value={true}>
        <DissolvedDeptPanel
          unit={dissolvedUnit}
          units={[parentUnit, dissolvedUnit]}
          setup={false}
          onClose={() => {}}
        />
      </UnitEdit>
    </QueryClientProvider>,
  );
  expect(editableHtml).toContain('id="act-dept-reactivate"');
  expect(editableHtml).toContain("OPS-1");
  expect(editableHtml).toContain(t("orgUnit.act.reactivate"));
  expect(editableHtml).toContain(t("orgUnit.reactivate.dissolvedChip"));

  const readOnlyHtml = renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <UnitEdit value={true}>
        <DissolvedDeptPanel
          unit={dissolvedUnit}
          units={[parentUnit, dissolvedUnit]}
          setup={false}
          readOnly
          onClose={() => {}}
        />
      </UnitEdit>
    </QueryClientProvider>,
  );
  expect(readOnlyHtml).not.toContain('id="act-dept-reactivate"');

  // Its end options say that it lies outside the reader's right.
  await answers(client, false);
  expect(panel()).not.toContain('id="act-dept-reactivate"');
});

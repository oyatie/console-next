// SPDX-License-Identifier: LicenseRef-Proprietary
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import type { GoLivePreview } from "@console/api/pending";
import { loadCatalog, t } from "@console/i18n";
import { Warnings } from "./go-live-items";
import { GoLiveDetails } from "./go-live-details";

beforeAll(() => loadCatalog("ko"));
const read = vi.hoisted(() => ({ items: [] as unknown[], placed: 2 }));
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: { items: read.items, placed: read.placed } }) }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ isPending: false, error: null, mutate: vi.fn() }) }));
const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) });
const entity = (id: string, name: string) => ({ id, closed_on: null, current: { name }, workplaces: [], registrations: [] });
// People with no legal entity are a go-live warning: payroll leaves them out and says how many.
const line = { code: "entity_unknown_people", count: 2, remedy: "place_people", records: [
  { kind: "employee", id: "00000000-0000-4000-8000-000000000001", name: "Kim", legal_entity_id: "00000000-0000-0000-0000-000000000000" },
  { kind: "employee", id: "00000000-0000-4000-8000-000000000002", name: "Lee", legal_entity_id: "00000000-0000-0000-0000-000000000000" },
] };

function render(entities: ReturnType<typeof entity>[]) {
  read.items = entities;
  return renderToStaticMarkup(<RouterContextProvider router={router}><Warnings items={[line]} /></RouterContextProvider>);
}

test("with one legal entity the warning places everyone in one click, with nothing to choose", () => {
  const html = render([entity("e1", "Entity A")]);
  expect(html).toContain('href="/people/unplaced"');
  expect(html).toContain(t("setup.golive.assign.run", { count: 2 }));
  expect(html).not.toContain(t("setup.golive.assign.placeholder"));
  expect(html).not.toContain('aria-disabled="true"');
});

test("the button promises only whom the click places, from the server's count, not the line's", () => {
  read.placed = 1;
  const html = render([entity("e1", "Entity A")]);
  read.placed = 2;
  expect(html).toContain(t("setup.golive.assign.run", { count: 1 }));
  expect(html).not.toContain(t("setup.golive.assign.run", { count: 2 }));
});

test("with nobody the click would place the button stays shut", () => {
  read.placed = 0;
  const html = render([entity("e1", "Entity A")]);
  read.placed = 2;
  expect(html).toContain('aria-disabled="true"');
});

test("with several legal entities the warning asks which one before placing", () => {
  const html = render([entity("e1", "Entity A"), entity("e2", "Entity B")]);
  expect(html).toContain(t("setup.golive.assign.placeholder"));
  expect(html).toContain('aria-disabled="true"');
});

test("the go-live table names the people with no legal entity in a row of their own", () => {
  const p = { phase: "SETUP", breakdown: [
    { kind: "legal_entity", id: "e1", name: "Entity A", legal_entity_id: "e1", people: 3, units: 1 },
    { kind: "legal_entity_unknown", id: "00000000-0000-0000-0000-000000000000", name: "", legal_entity_id: "00000000-0000-0000-0000-000000000000", people: 1, units: 0 },
  ], facts: { prepared_grants: 0, grants_effective_in_setup: 0, hr_accounts_invited: 0, hr_accounts_enrolled: 0 },
  roles_becoming_active: [], access_admin_holders: [], hr_accounts_with_no_grant: [] } as unknown as GoLivePreview;
  const html = renderToStaticMarkup(<RouterContextProvider router={router}><GoLiveDetails p={p} /></RouterContextProvider>);
  expect(html).toContain(t("setup.golive.details.legal_entity_unknown"));
  expect(html).not.toContain(`${t("setup.golive.details.workplace")} · `);
});

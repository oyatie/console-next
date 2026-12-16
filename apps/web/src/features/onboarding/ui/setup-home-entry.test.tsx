// SPDX-License-Identifier: LicenseRef-Proprietary
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import type { Checklist, ChecklistStep } from "@console/api/pending";
import { loadCatalog } from "@console/i18n";
import { entitiesRef } from "../../../reference/entity/api";
import { SetupHome } from "./setup-home";

// One legal entity on file with no workplace yet; every other read is empty.
vi.mock("../../../lib/react/command", async (original) => ({ ...(await original<typeof import("../../../lib/react/command")>()), useCommand: () => ({ mutate: vi.fn(), error: null, isPending: false }) }));
vi.mock("@tanstack/react-query", () => ({ useQueryClient: () => ({}), useQuery: (opts: { queryFn?: unknown }) => opts.queryFn === entitiesRef.queryFn
  ? { data: { items: [{ id: "le-1", closed_on: null, primary_workplace_id: null }] }, isSuccess: true, isFetching: false }
  : { data: { items: [], blockers: [] }, isSuccess: true, isFetching: false } }));
beforeAll(() => loadCatalog("ko"));

const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) });
const step = (key: ChecklistStep["key"], action: string): ChecklistStep => ({
  key, group: "company", state: "todo", action, can_act: true, needs: "org::edit", skippable: false,
  counts: { entities: 1, workplaces: 0, units: 0, people: 0, unplaced: 0, entity_unknown: 0 }, paths: ["one"],
} as ChecklistStep);

test("a workplace step that is not the open one still goes straight to the workplace form of the legal entity that has none", () => {
  const steps = [step("entity", "add_registration"), step("workplace", "create_primary_workplace")];
  const c = { phase: "SETUP", go_live_at: null, done: 0, total: 2, steps, summary: { people: 0, placed: 0, unplaced: 0, entity_unknown: 0, progress: 0 } } as Checklist;
  const html = renderToStaticMarkup(<RouterContextProvider router={router}><SetupHome c={c} q={{ isPending: false, error: null, data: {}, refetch: () => undefined }} title="" titleId="home-title" /></RouterContextProvider>);
  const rows = html.split("data-step=").slice(1).map((row) => row.split("</tr>")[0]!);
  expect(rows[1]).toContain('href="/org/entities/le-1/workplaces/new"');
  expect(rows[1]).not.toContain('href="/org/entities"');
});

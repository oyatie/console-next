// SPDX-License-Identifier: LicenseRef-Proprietary
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import type { Checklist, ChecklistStep } from "@console/api/pending";
import { loadCatalog, t } from "@console/i18n";
import { SetupHome } from "./setup-home";

// Step owners released: an owner can be assigned to each step the viewer can do.
vi.mock("../../../lib/release-toggles", async (original) => ({ ...(await original<typeof import("../../../lib/release-toggles")>()), useReleaseToggle: () => true }));
vi.mock("../../../lib/react/command", async (original) => ({ ...(await original<typeof import("../../../lib/react/command")>()), useCommand: () => ({ mutate: vi.fn(), error: null, isPending: false }) }));
vi.mock("@tanstack/react-query", () => ({ useQueryClient: () => ({}), useQuery: () => ({ data: { items: [{ id: "u-1", display_name: "김담당", is_active: true }] }, isSuccess: true, isFetching: false }) }));
beforeAll(() => loadCatalog("ko"), 60_000);

const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) });
const step = (key: ChecklistStep["key"], extra: Partial<ChecklistStep> = {}): ChecklistStep => ({
  key, group: "company", state: "todo", action: "register", can_act: true, needs: "org::edit", skippable: false,
  counts: { entities: 0, workplaces: 0, units: 0, people: 0, unplaced: 0, entity_unknown: 0 }, paths: ["one"], ...extra,
});
const checklist = (steps: ChecklistStep[]): Checklist => ({ phase: "SETUP", go_live_at: null, done: 0, total: steps.length, steps,
  summary: { people: 0, placed: 0, unplaced: 0, entity_unknown: 0, progress: 0 } });
const render = (c: Checklist) => renderToStaticMarkup(<RouterContextProvider router={router}>
  <SetupHome c={c} q={{ isPending: false, error: null, data: {}, refetch: () => undefined }} title="할 일" titleId="home-title" />
</RouterContextProvider>);

// A row's one control is its action, so Tab from a focused row reaches that action first; who owns the step is
// assigned in the step's pane.
test("with step owners on, a row keeps one control, its action, and the open step's pane carries the owner choice", () => {
  const html = render(checklist([step("entity", { owner: { user_id: "u-1", display_name: "김담당" } } as Partial<ChecklistStep>), step("workplace")]));
  const rows = [...html.matchAll(/<tr[^>]*data-step=""[^>]*>[\s\S]*?<\/tr>/g)].map((m) => m[0]);
  for (const row of rows) expect(row.match(/<(a|button)[\s>]/g)?.length ?? 0).toBeLessThanOrEqual(1);
  expect(rows[0]).toContain("김담당");
  expect(rows[0]).not.toContain(t("setup.owner.change"));
  const pane = html.match(/<aside[^>]*data-pane="record"[\s\S]*?<\/aside>/)![0];
  expect(pane).toContain(t("setup.owner.change"));
  expect(pane).toContain("김담당");
});

// SPDX-License-Identifier: LicenseRef-Proprietary
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import type { Checklist, ChecklistStep } from "@console/api/pending";
import { loadCatalog, t } from "@console/i18n";
import { SetupHome } from "./setup-home";

// Start over is offered on Home only once its release toggle is on; every read is empty.
const released = new Set<string>();
vi.mock("../../../lib/release-toggles", async (original) => ({
  ...(await original<typeof import("../../../lib/release-toggles")>()),
  useReleaseToggle: (name: string) => released.has(name),
}));
vi.mock("../../../lib/react/command", async (original) => ({ ...(await original<typeof import("../../../lib/react/command")>()), useCommand: () => ({ mutate: vi.fn(), error: null, isPending: false }) }));
vi.mock("@tanstack/react-query", () => ({ useQueryClient: () => ({}), useQuery: () => ({ data: { items: [], blockers: [] }, isSuccess: true, isFetching: false }) }));
beforeAll(() => loadCatalog("ko"));

const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) });
// Someone who may edit the org, the condition Home offers start over under.
const org = { key: "org", group: "operations", state: "todo", action: "register", can_act: true, needs: "org::edit", skippable: false,
  counts: { entities: 1, workplaces: 1, units: 0, people: 0, unplaced: 0, entity_unknown: 0 }, paths: ["one"] } as ChecklistStep;
const home = () => renderToStaticMarkup(<RouterContextProvider router={router}><SetupHome
  c={{ phase: "SETUP", go_live_at: null, done: 0, total: 1, steps: [org], summary: { people: 0, placed: 0, unplaced: 0, entity_unknown: 0, progress: 0 } } as Checklist}
  q={{ isPending: false, error: null, data: {}, refetch: () => undefined }} title="" titleId="home-title" /></RouterContextProvider>);

test("Home offers start over only while its release toggle is on", () => {
  released.clear();
  expect(home()).not.toContain(t("setupStartOver.open"));
  released.add("setup-start-over");
  expect(home()).toContain(t("setupStartOver.open"));
});

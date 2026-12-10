// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { authzQuery, myAccessQuery, type AccessEffective } from "../../../reference/authz/api";
import { PeopleDirectory } from "../People";

vi.mock("@tanstack/react-router", async importOriginal => ({
  ...await importOriginal<typeof import("@tanstack/react-router")>(),
  getRouteApi: () => ({ useSearch: () => ({}), useNavigate: () => () => {}, useRouteContext: () => ({ peopleAccess: { roster: { domain: "hr_basic", level: "view" }, unplaced: { domain: "hr_basic", level: "edit", tenant: true } } }) }),
}));
vi.mock("./roster-page", () => ({ RosterPage: ({ manage }: { manage: boolean }) => <div data-roster={manage ? "manage" : "read"} /> }));
beforeAll(() => loadCatalog("ko"));

const entry = (level: "view" | "edit") => ({ grant_id: "grant", role_name_ko: "인사 조회", domain: "hr_basic", level, enforcement: "ENFORCED", scope: { kind: "LEGAL_ENTITY" } });

async function directory(levels: ("view" | "edit")[]) {
  const client = new QueryClient();
  // The capability list as read at sign-in, before any grant: the screen must not decide from it.
  await client.fetchQuery({ ...authzQuery, queryFn: async () => ({ capabilities: [] }) });
  await client.fetchQuery({ ...myAccessQuery, queryFn: async () => ({ is_ops: false, entries: levels.map(entry) }) as unknown as AccessEffective });
  const root = createRootRoute({ component: PeopleDirectory });
  const router = createRouter({ routeTree: root, history: createMemoryHistory({ initialEntries: ["/"] }) });
  await router.load();
  return renderToStaticMarkup(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
}

test("an account with no directory grant sees one refusal", async () => {
  const html = await directory([]);
  expect(html).toContain(t("common.denied.title.plain"));
  expect(html).not.toContain("data-roster");
  expect(html).not.toContain(t("accounts.noMatch.title"));
  expect(html.split(`aria-label="${t("common.denied.title.plain")}"`)).toHaveLength(2);
});

test("a grant the server's access read holds opens the roster though the capability list predates it", async () => {
  const read = await directory(["view"]);
  expect(read).toContain('data-roster="read"');
  expect(read).not.toContain(t("common.denied.title.plain"));
  expect(await directory(["view", "edit"])).toContain('data-roster="manage"');
});

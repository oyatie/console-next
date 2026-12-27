// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { ApiError, authzQuery, myAccessQuery, type AccessEffective } from "../../../reference/authz/api";
import { PeopleDirectory } from "../People";

vi.mock("@tanstack/react-router", async importOriginal => ({
  ...await importOriginal<typeof import("@tanstack/react-router")>(),
  getRouteApi: () => ({ useSearch: () => ({}), useNavigate: () => () => {}, useRouteContext: () => ({ peopleAccess: { roster: { domain: "hr_basic", level: "view" }, unplaced: { domain: "hr_basic", level: "edit", tenant: true } } }) }),
}));
vi.mock("./roster-page", () => ({ RosterPage: ({ manage, switcher }: { manage: boolean; switcher?: ReactNode }) => <div data-roster={manage ? "manage" : "read"}>{switcher}</div> }));
beforeAll(() => loadCatalog("ko"));

type Held = { level: "view" | "edit"; kind?: "TENANT" | "LEGAL_ENTITY" | "WORKPLACE" };
const entry = ({ level, kind = "LEGAL_ENTITY" }: Held) => ({ grant_id: "grant", role_name_ko: "HR reader", domain: "hr_basic", level, enforcement: "ENFORCED", scope: { kind } });

async function directory(held: Held[], capabilities: "read" | "unread" | "failed" = "read", holds: string[] = []) {
  // A static render cannot retry, so a failed read stays failed.
  const client = new QueryClient({ defaultOptions: { queries: { retryOnMount: false } } });
  // The capability list as read at sign-in, before any grant: the screen must not decide from it.
  if (capabilities === "read") await client.fetchQuery({ ...authzQuery, queryFn: async () => ({ capabilities: holds.map(feature => ({ feature, permission: "allow" })) }) });
  if (capabilities === "failed") await client.fetchQuery({ ...authzQuery, retry: false, queryFn: async () => { throw new ApiError(500, "internal", "", [], undefined, true); } }).catch(() => undefined);
  await client.fetchQuery({ ...myAccessQuery, queryFn: async () => ({ is_ops: false, entries: held.map(entry) }) as unknown as AccessEffective });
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
  const read = await directory([{ level: "view" }]);
  expect(read).toContain('data-roster="read"');
  expect(read).not.toContain(t("common.denied.title.plain"));
  expect(await directory([{ level: "view" }, { level: "edit" }])).toContain('data-roster="manage"');
});

// The server keeps a part-tenant grant to its own people, so a reader or editor over one workplace works the roster
// as one over the tenant does; the read itself returns only the people the grant reaches.
test("a grant over part of the tenant opens the roster at its level", async () => {
  expect(await directory([{ level: "view", kind: "WORKPLACE" }])).toContain('data-roster="read"');
  expect(await directory([{ level: "view", kind: "WORKPLACE" }, { level: "edit", kind: "WORKPLACE" }])).toContain('data-roster="manage"');
});

// The roster's export still reads the capability list: drawn before it lands, the command would arrive after the rows.
test("the roster waits for the capability list", async () => {
  expect(await directory([{ level: "view" }], "unread")).not.toContain("data-roster");
});

test("a failed capability list shows its failure in place of the roster", async () => {
  const failed = await directory([{ level: "view" }], "failed");
  expect(failed).not.toContain("data-roster");
  expect(failed).toContain(t("common.loadFailed.title"));
  expect(failed).toContain(t("common.retry"));
});

test("the way to the accounts stands with whoever may invite them", async () => {
  const accounts = t("people.tab.accounts");
  expect(await directory([{ level: "edit" }])).not.toContain(accounts);
  expect(await directory([{ level: "edit" }], "read", ["user_manage"])).toContain(accounts);
});

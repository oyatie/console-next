// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { beforeAll, expect, test } from "vitest";
import type { LegalEntity } from "@console/api/pending";
import { loadCatalog, t } from "@console/i18n";
import { myAccessQuery } from "../../../reference/authz/api";
import { ApiError, entityHistoryQuery, entityQuery, registrationHistoryQuery } from "../api";
import { PagePhase } from "../../../ui/page/page-scope";
import { EntityRecord } from "./entity-record";
import { RegistryCard } from "./record-registry-card";
import type { Act } from "./record-revise-sheet";

beforeAll(() => loadCatalog("ko"));

test.each(["overview", "certificates", "workplaces", "officers", "documents", "history"] as const)("the record opens the accepted %s URL tab under its shared head", async (tab) => {
  const entity = {
    id: "entity", biz_kind: "CORPORATION", can_manage: false,
    current: { name: "주식회사 누리", representatives: ["김대표", "이대표"], directors: [] },
    registrations: [], workplaces: [], scheduled: [], identity_problems: [], name_reviews: [],
    regular_workers: { value: null, status: "HOLD", live_headcount: 0, missing: [], basis: "LSA_DECREE_7_2" },
  } as unknown as LegalEntity;
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false, retry: false } } });
  await client.fetchQuery({ ...entityQuery(entity.id), queryFn: async () => entity });
  await client.fetchQuery({ ...entityHistoryQuery(entity.id), queryFn: async () => ({ items: [] }) });
  const root = createRootRoute();
  const app = createRoute({ getParentRoute: () => root, id: "app" });
  // Browser coverage exercises the production search validator and URL writes.
  const detail = createRoute({ getParentRoute: () => app, path: "/org/entities/$id", validateSearch: (search) => search });
  const router = createRouter({ routeTree: root.addChildren([app.addChildren([detail])]), history: createMemoryHistory({ initialEntries: [`/org/entities/${entity.id}?tab=${tab}`] }) });
  await router.load();
  const out = renderToStaticMarkup(<QueryClientProvider client={client}><RouterContextProvider router={router}><EntityRecord id={entity.id} /></RouterContextProvider></QueryClientProvider>).replace(/<template>[\s\S]*?<\/template>/g, "");
  expect(out).toContain("<header");
  expect(out).toContain('data-band="true"');
  expect(out).toContain('role="tablist"');
  const selected = out.match(/<[^>]*aria-selected="true"[^>]*role="tab"[^>]*>[^<]*/g);
  expect(selected).toHaveLength(1);
  expect(selected![0]).toContain(t(`entityRecord.tab.${tab}`));
  expect(out).toContain(t("entity.list.title"));
  expect(out).toContain('href="/org/entities"');
  if (tab === "officers") {
    expect(out).toContain("김대표");
    expect(out).toContain("이대표");
    expect(out).toContain(t("entityRecord.officers.none"));
    expect(out.match(/<li>김대표<\/li>|<li>이대표<\/li>/g)).toHaveLength(2);
  }
  const registry = renderToStaticMarkup(<RegistryCard e={entity} act={{ field: () => {} } as unknown as Act} />);
  expect(registry).toContain("김대표");
  expect(registry).toContain("이대표");
  client.clear();
});

test("the shared phase holds the first record paint and later reads preserve its disabled actions", async () => {
  const entity = {
    id: "entity", biz_kind: "CORPORATION", can_manage: true,
    current: { name: "주식회사 누리", representatives: [], directors: [] },
    registrations: [], workplaces: [], scheduled: [], identity_problems: [], name_reviews: [],
    regular_workers: { value: null, status: "HOLD", live_headcount: 0, missing: [], basis: "LSA_DECREE_7_2" },
  } as unknown as LegalEntity;
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false, retry: false } } });
  await client.fetchQuery({ ...entityQuery(entity.id), queryFn: async () => entity });
  await client.fetchQuery({ ...entityHistoryQuery(entity.id), queryFn: async () => ({ items: [] }) });
  const root = createRootRoute();
  const app = createRoute({ getParentRoute: () => root, id: "app" });
  const detail = createRoute({ getParentRoute: () => app, path: "/org/entities/$id", component: () => <EntityRecord id={entity.id} /> });
  const router = createRouter({ routeTree: root.addChildren([app.addChildren([detail])]), history: createMemoryHistory({ initialEntries: [`/org/entities/${entity.id}`] }) });
  await router.load();
  const markup = (settled = true) => renderToStaticMarkup(<PagePhase value={{ slot: null, settled }}><QueryClientProvider client={client}><RouterContextProvider router={router}><EntityRecord id={entity.id} /></RouterContextProvider></QueryClientProvider></PagePhase>);
  expect(markup(false)).not.toContain('data-read-layout="record"');
  expect(markup(false)).toContain(t("entityRecord.registry.title"));
  const pending = markup();
  expect(pending).toContain(t("entityRecord.tabs"));
  expect(pending).toContain(t("entityRecord.registry.title"));
  expect(pending).not.toContain('data-read-layout="list"');
  const actions = (html: string) => [
    html.match(/<a\b[^>]*>[\s\S]*?<\/a>/g)?.find(tag => tag.includes(t("entityRecord.action.addWorkplace"))),
    html.match(/<button\b[^>]*>[\s\S]*?<\/button>/g)?.find(tag => tag.includes(t("entityRecord.action.editByCert"))),
  ];
  const [add, edit] = actions(pending);
  expect(add).toContain('aria-disabled="true"');
  expect(add).not.toContain('href=');
  expect(edit).toContain('disabled=""');
  await client.fetchQuery({ ...myAccessQuery, queryFn: async () => ({ phase: "OPERATING" as const }) });
  for (const action of actions(markup())) {
    expect(action).toBeDefined();
    expect(action).not.toContain('disabled=');
  }
  await expect(client.fetchQuery({ ...entityQuery(entity.id), queryFn: async () => { throw new ApiError(503, "service_unavailable", "unavailable"); } })).rejects.toMatchObject({ status: 503 });
  expect(markup(false)).toContain(t("common.retry"));
  client.clear();
});

test("the history tab counts the certificates' chains its panel lists, as the side column does", async () => {
  const entity = {
    id: "entity", biz_kind: "CORPORATION", can_manage: false,
    current: { name: "Nuri", representatives: [], directors: [] },
    registrations: [{ id: "reg-1", closed_on: null, brn: { value: "1234567890", display: "123-45-67890" }, current: { opened_on: "2020-01-01", business_types: [] }, verification: { status: "UNVERIFIED" } }],
    workplaces: [], scheduled: [], identity_problems: [], name_reviews: [],
    regular_workers: { value: null, status: "HOLD", live_headcount: 0, missing: [], basis: "LSA_DECREE_7_2" },
  } as unknown as LegalEntity;
  const revision = (version: number) => ({ version, effective_from: "2026-12-15", recorded_at: `2026-12-15T05:0${version}:00Z`, change_mode: "SETUP", changes: [] });
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false, retry: false } } });
  await client.fetchQuery({ ...entityQuery(entity.id), queryFn: async () => entity });
  await client.fetchQuery({ ...entityHistoryQuery(entity.id), queryFn: async () => ({ items: [revision(2), revision(1)] }) });
  await client.fetchQuery({ ...registrationHistoryQuery("reg-1"), queryFn: async () => ({ items: [revision(3), revision(0), revision(1)] }) });
  const root = createRootRoute();
  const app = createRoute({ getParentRoute: () => root, id: "app" });
  const detail = createRoute({ getParentRoute: () => app, path: "/org/entities/$id", validateSearch: (search) => search });
  const router = createRouter({ routeTree: root.addChildren([app.addChildren([detail])]), history: createMemoryHistory({ initialEntries: [`/org/entities/${entity.id}?tab=overview`] }) });
  await router.load();
  const out = renderToStaticMarkup(<QueryClientProvider client={client}><RouterContextProvider router={router}><EntityRecord id={entity.id} /></RouterContextProvider></QueryClientProvider>);
  const tabs = out.slice(out.indexOf('role="tablist"')).replace(/<[^>]+>/g, " ").replace(/\s+/g, " ");
  expect(tabs).toContain(`${t("entityRecord.tab.history")} 5 `);
  client.clear();
});

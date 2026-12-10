// SPDX-License-Identifier: LicenseRef-Proprietary
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import type { AccessEffective } from "../../../reference/authz/api";
import type { Finding } from "../api";

vi.mock("react", async original => ({
  ...(await original<typeof import("react")>()),
  useSyncExternalStore: (_subscribe: unknown, snapshot: () => unknown) => snapshot(),
}));

vi.mock("@tanstack/react-router", async original => ({
  ...(await original<typeof import("@tanstack/react-router")>()),
  ...await import("@console/i18n").then(({ t }) => ({
    // The router's registered not-found page; the mock specs show the real one ("Page not found").
    useRouter: () => ({ options: { defaultNotFoundComponent: () => createElement("h1", null, t("common.notFound.title")) } }),
  })),
  Link: ({ children, to }: { children?: unknown; to?: string }) => createElement("span", { "data-to": to ?? "/" }, children as never),
}));

afterEach(() => {
  vi.unstubAllGlobals();
});

const finding: Finding = {
  id: "00000000-0000-4000-8000-000000000042",
  org_id: "00000000-0000-4000-8000-000000000004",
  detector_id: "anomaly.self_approval",
  entity_type: "payroll_draft_run",
  entity_id: "RUN-1",
  score: 1,
  severity: "HIGH",
  evidence: {},
  status: "OPEN",
  detected_at: "2026-12-09T00:00:00Z",
  created_at: "2026-12-09T00:00:00Z",
  updated_at: "2026-12-09T00:00:00Z",
};

const caps = [
  { feature: "served_integrity_findings", permission: "allow" as const, branch_scope: { kind: "all" as const }, org_wide: true, scoped: false },
  { feature: "served_integrity_triage", permission: "allow" as const, branch_scope: { kind: "all" as const }, org_wide: true, scoped: false },
];

const routes = {
  "/": { options: { path: "/", staticData: { access: "signed-in" as const } } },
  "/settings": { options: { path: "/settings", staticData: { access: { domain: "settings" as const, level: "view" as const } } } },
  "/audit/findings": { options: { path: "/audit/findings", staticData: { access: { servedCapability: "served_integrity_findings" as const } } } },
};
const noGrants = { is_ops: false, entries: [] } as unknown as AccessEffective;

async function loadWithToggles(enabled: string[]) {
  vi.resetModules();
  vi.stubGlobal("fetch", vi.fn(async () => Response.json({ enabled })));
  const i18n = await import("@console/i18n");
  await i18n.loadCatalog("ko");
  const toggles = await import("../../../lib/release-toggles");
  await toggles.releaseTogglesRead;
  const served = await import("../../../reference/authz/ui/use-documents-served");
  const nav = await import("../../../shell/nav");
  const settings = await import("../../../shell/use-settings-views");
  const authzApi = await import("../../../reference/authz/api");
  const record = await import("./finding-record");
  const page = await import("./findings");
  return { i18n, served, nav, settings, authzApi, record, page };
}

test("integrity-findings toggle keeps /audit/findings and served_integrity_triage off by default and enables them when listed", async () => {
  const off = await loadWithToggles([]);
  expect(off.served.canUseServed("served_integrity_findings", caps)).toBe(false);
  expect(off.served.canUseServed("served_integrity_triage", caps)).toBe(false);
  expect(off.nav.tenantNav(noGrants, routes, false, { pathname: "/", findings: true }).flatMap(g => g.links.map(l => l.to)))
    .not.toContain("/audit/findings");
  expect(off.settings.settingsHostedLinks(Object.values(routes), noGrants, { findings: true }).map(l => l.to))
    .not.toContain("/audit/findings");

  const clientOff = new QueryClient({ defaultOptions: { queries: { enabled: false } } });
  await clientOff.fetchQuery({ ...off.authzApi.authzQuery, queryFn: async () => ({ capabilities: caps }) });
  expect(renderToStaticMarkup(createElement(QueryClientProvider, { client: clientOff }, createElement(off.page.Findings)))).toBe("");
  expect(renderToStaticMarkup(createElement(QueryClientProvider, { client: clientOff }, createElement(off.record.FindingRecord, { row: finding }))))
    .not.toContain(off.i18n.t("audit.findings.triage"));
  clientOff.clear();

  const on = await loadWithToggles(["integrity-findings"]);
  expect(on.served.canUseServed("served_integrity_findings", caps)).toBe(true);
  expect(on.served.canUseServed("served_integrity_triage", caps)).toBe(true);
  expect(on.nav.tenantNav(noGrants, routes, false, { pathname: "/", findings: true }).flatMap(g => g.links.map(l => l.to)))
    .toContain("/audit/findings");
  expect(on.settings.settingsHostedLinks(Object.values(routes), noGrants, { findings: true }).map(l => l.to))
    .toContain("/audit/findings");

  const clientOn = new QueryClient({ defaultOptions: { queries: { enabled: false } } });
  await clientOn.fetchQuery({ ...on.authzApi.authzQuery, queryFn: async () => ({ capabilities: caps }) });
  expect(renderToStaticMarkup(createElement(QueryClientProvider, { client: clientOn }, createElement(on.record.FindingRecord, { row: finding }))))
    .toContain(on.i18n.t("audit.findings.triage"));
  clientOn.clear();
});

test("AccessGate keeps integrity findings in loading while toggles are unread and returns not-found once unreleased", async () => {
  vi.resetModules();
  let resolveFetch!: (res: Response) => void;
  vi.stubGlobal("fetch", vi.fn(() => new Promise<Response>((resolve) => { resolveFetch = resolve; })));
  const i18n = await import("@console/i18n");
  await i18n.loadCatalog("en");
  const toggles = await import("../../../lib/release-toggles");
  const { AccessGate } = await import("../../../reference/authz/ui/access-gate");

  const secret = "secret";
  // Unread toggle list must stay loading so a released tenant never flashes a denial or 404.
  const pendingClient = new QueryClient({ defaultOptions: { queries: { enabled: false } } });
  const pendingHtml = renderToStaticMarkup(
    <QueryClientProvider client={pendingClient}>
      <AccessGate servedCapability="served_integrity_findings" layout="list">
        <span>{secret}</span>
      </AccessGate>
    </QueryClientProvider>,
  );
  expect(pendingHtml).not.toContain(secret);
  expect(pendingHtml).not.toContain(i18n.t("common.notFound.title"));
  expect(pendingHtml).not.toContain("Request access");
  pendingClient.clear();

  // Once settled without integrity-findings, the gate renders not-found rather than 403 Denied.
  resolveFetch(Response.json({ enabled: [] }));
  await toggles.releaseTogglesRead;
  const closedClient = new QueryClient({ defaultOptions: { queries: { enabled: false } } });
  const closedHtml = renderToStaticMarkup(
    <QueryClientProvider client={closedClient}>
      <AccessGate servedCapability="served_integrity_findings" layout="list">
        <span>{secret}</span>
      </AccessGate>
    </QueryClientProvider>,
  );
  expect(closedHtml).not.toContain(secret);
  expect(closedHtml).toContain(i18n.t("common.notFound.title"));
  expect(closedHtml).not.toContain(i18n.t("common.read.notFound.title"));
  expect(closedHtml).not.toContain("Request access");
  closedClient.clear();
});

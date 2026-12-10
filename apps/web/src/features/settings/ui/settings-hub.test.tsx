// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { AccessEffective } from "../../../reference/authz/api";
import { queryDefaults } from "../../../lib/react/query-defaults";
import { settingsQuery } from "../../../reference/settings/api";
import { settingsHostedLinks } from "../../../shell/use-settings-views";
import { SettingsHubView } from "./settings-hub";

beforeAll(() => loadCatalog("ko"));

test("SettingsHubView preserves queryDefaults.retry on the shared settingsQuery cache entry", async () => {
  const client = new QueryClient({
    defaultOptions: {
      queries: {
        ...queryDefaults,
        enabled: false,
      },
    },
  });
  const router = createRouter({
    routeTree: createRootRoute({ component: () => <SettingsHubView rows={[]} /> }),
    history: createMemoryHistory({ initialEntries: ["/settings"] }),
  });
  await router.load();
  try {
    renderToStaticMarkup(
      <QueryClientProvider client={client}>
        <RouterProvider router={router} />
      </QueryClientProvider>,
    );
    expect(client.getQueryCache().find(settingsQuery)?.options.retry).toBe(queryDefaults.retry);
  } finally {
    client.clear();
  }
});

test("settingsHostedLinks gates access and audit destinations on server grants and fallbacks", () => {
  const routes = [
    { options: { path: "/access", staticData: { access: { domain: "access" as const, level: "view" as const } } } },
    { options: { path: "/audit", staticData: { access: { domain: "audit" as const, level: "view" as const } } } },
    { options: { path: "/audit/support-access", staticData: { access: "signed-in" as const } } },
    { options: { path: "/audit/evidence", staticData: { access: { servedCapability: "documents" as const } } } },
    { options: { path: "/audit/findings", staticData: { access: { servedCapability: "served_integrity_findings" as const } } } },
    { options: { path: "/audit/location-consents", staticData: { access: { servedCapability: "served_location_consent_ledger" as const } } } },
  ];
  const ops = { is_ops: true, entries: [] } as unknown as AccessEffective;
  const none = { is_ops: false, entries: [] } as unknown as AccessEffective;
  const accessOnly = { is_ops: false, entries: [{ grant_id: "g", domain: "access", level: "view", scope: { kind: "TENANT" }, enforcement: "ENFORCED" }] } as unknown as AccessEffective;

  expect(settingsHostedLinks(routes, undefined)).toEqual([]);
  expect(settingsHostedLinks(routes, ops).map(l => l.to)).toEqual(["/access", "/audit"]);
  expect(settingsHostedLinks(routes, ops, { modules: [{ key: "access", ready: false, unblock: null }] }).map(l => l.to)).toEqual(["/audit"]);
  expect(settingsHostedLinks(routes, accessOnly).map(l => l.to)).toEqual(["/access"]);
  expect(settingsHostedLinks(routes, none, { supportApproval: true, evidenceVault: true, findings: true, consents: true }).map(l => l.to))
    .toEqual(["/audit/support-access", "/audit/evidence", "/audit/findings", "/audit/location-consents"]);
});

test("SettingsHubView renders hosted governance cards and navigation links", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false } } });
  const router = createRouter({
    routeTree: createRootRoute({
      component: () => (
        <SettingsHubView
          rows={[]}
          interactive
          onSelectSection={() => {}}
          hosted={[
            { to: "/access", label: "shell.link.access" },
            { to: "/audit", label: "shell.link.audit" },
          ]}
        />
      ),
    }),
    history: createMemoryHistory({ initialEntries: ["/settings"] }),
  });
  await router.load();
  try {
    const html = renderToStaticMarkup(
      <QueryClientProvider client={client}>
        <RouterProvider router={router} />
      </QueryClientProvider>,
    );
    expect(html).toContain(`href="/access"`);
    expect(html).toContain(t("shell.link.access"));
    expect(html).toContain(`href="/audit"`);
    expect(html).toContain(t("shell.link.audit"));
  } finally {
    client.clear();
  }
});

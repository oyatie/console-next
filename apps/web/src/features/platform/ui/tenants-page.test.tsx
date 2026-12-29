// SPDX-License-Identifier: LicenseRef-Proprietary
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import type { ReactNode } from "react";
import { beforeAll, expect, test, vi } from "vitest";
import { i18n, loadCatalog, t } from "@console/i18n";
import { queryPath } from "../../../lib/query";
import { TenantsPage } from "./tenants-page";
import type { Org } from "../api";

const state = vi.hoisted(() => ({ search: {} as { q?: string; sel?: string }, tenants: [] as unknown[], navigate: vi.fn() }));
// Base-worktree runs share node_modules; load this checkout's catalogs instead of its workspace symlink.
vi.mock("@console/i18n", async () => await import("../../../../../../packages/i18n/src/index"));
vi.mock("@tanstack/react-router", () => ({
  getRouteApi: () => ({ useSearch: () => state.search, useNavigate: () => state.navigate }),
  Link: ({ children, to }: { children: ReactNode; to: string }) => <span data-to={to}>{children}</span>,
}));
vi.mock("@tanstack/react-query", async (original) => ({
  ...await original<typeof import("@tanstack/react-query")>(),
  useQuery: (q: Parameters<typeof queryPath>[0]) => {
    const path = queryPath(q);
    if (path === "/api/platform/orgs") return { isSuccess: true, isPending: false, isFetching: false, error: null, refetch: () => {}, data: state.tenants };
    if (path === "/api/platform/groups") return { isSuccess: true, isPending: false, isFetching: false, error: null, refetch: () => {}, data: [] };
    return { isSuccess: true, isPending: false, isFetching: false, error: null, refetch: () => {}, data: { tenants: [], notices: [], registration_check_notices: [] } };
  },
}));
vi.mock("../../../lib/react/query-state", () => ({ QueryState: ({ children }: { children: () => ReactNode }) => children() }));
vi.mock("../../../lib/react/support-lookup", () => ({ SupportLookup: () => null, SupportLookupForm: () => null }));
vi.mock("./key-notices", () => ({ KeyNotices: () => null }));
vi.mock("./onboard-form", () => ({ OnboardDialog: () => null }));
vi.mock("./code-dialog", () => ({ CodeDialog: () => null }));
vi.mock("./tenant-console-panel", () => ({ TenantConsolePanel: () => <div data-tenant-panel /> }));

beforeAll(async () => {
  await Promise.all([loadCatalog("ko"), loadCatalog("en")]);
  state.tenants = [
    { id: "platform", name: "Vendor", slug: "platform", status: "ACTIVE" },
    { id: "alpha", name: "Alpha", slug: "alpha", status: "ACTIVE" },
    { id: "beta", name: "Beta", slug: "beta", status: "ACTIVE" },
    { id: "gamma", name: "Gamma", slug: "gamma", status: "SUSPENDED" },
    { id: "delta", name: "Delta", slug: "delta", status: "ARCHIVED" },
  ].map((org) => ({ ...org, group_name: null, created_at: "2026-10-25T00:00:00Z", updated_at: "2026-10-25T00:00:00Z" }) as Org);
});

const render = (locale: "ko" | "en", search: typeof state.search) => {
  i18n.set(locale);
  state.search = search;
  return renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><TenantsPage /></QueryClientProvider>);
};

test.each(["ko", "en"] as const)("%s status stat totals stay global while the rows are searched", (locale) => {
  const html = render(locale, { q: "Alpha" });
  for (const [view, n] of [["active", 2], ["suspended", 1], ["archived", 1], ["all", 4]] as const) {
    expect(html).toMatch(new RegExp(`<dt[^>]*><button[^>]*>${t(`tenants.view.${view}`)}</button></dt><dd[^>]*>${n}</dd>`));
  }
  expect(html).toContain('data-id="alpha"');
  expect(html).not.toContain('data-id="beta"');
});

test.each(["ko", "en"] as const)("%s list reserves no panel until a customer account is selected", (locale) => {
  const html = render(locale, {});
  expect(html).not.toContain("<aside");
  expect(render(locale, { sel: "alpha" })).toContain("data-tenant-panel");
});

test.each(["ko", "en"] as const)("%s search has an accessible label and no-match reset action", (locale) => {
  const html = render(locale, { q: "missing-customer" });
  expect(html).toContain(`type="search"`);
  expect(html).toContain(`aria-label="${t("tenants.search")}"`);
  expect(html).toContain("“missing-customer”");
  expect(html).toContain(`>${t("tenants.rail.reset")}</button>`);
});

for (const count of [0, 1]) test.each(["ko", "en"] as const)(`%s empty customer list with ${count} platform rows offers only its empty-card create action`, locale => {
  const saved = state.tenants;
  state.tenants = count ? saved.filter(org => (org as Org).slug === "platform") : [];
  try {
    const html = render(locale, {});
    expect(html).not.toContain(`aria-label="${t("tenants.search")}"`);
    expect(html).not.toContain(`aria-label="${t("tenants.stat.label")}"`);
    expect(html.split(t("tenants.create"))).toHaveLength(2);
    expect(html).toMatch(new RegExp(`class="state__actions"[\\s\\S]*${t("tenants.create")}`));
  } finally { state.tenants = saved; }
});

test("an erasure that waits for a person says so in its customer's row", () => {
  const rows = state.tenants;
  state.tenants = rows.map((org) => {
    const { id } = org as Org;
    if (id === "delta") return { ...(org as Org), erase_notice: "RECONFIRM", erase_notice_since: "2026-10-25T00:00:00Z" };
    if (id === "gamma") return { ...(org as Org), erase_notice: "OVERDUE", erase_notice_since: new Date().toISOString() };
    return { ...(org as Org), audit_rows_late_days: 5, audit_rows_days_left: 2 };
  });
  const html = render("ko", {});
  state.tenants = rows;
  expect(html).toContain(t("tenants.erase.reconfirm"));
  expect(html).toContain(t("tenants.erase.overdue", { days: 0 }));
  expect(html).toContain(t("tenants.auditRows.late"));
});

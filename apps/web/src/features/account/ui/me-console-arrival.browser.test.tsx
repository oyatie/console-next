// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { expect as dom } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { clearShifts, recordShifts } from "../../../../../../e2e/stability";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

const ME = "/api/v1/users/me", PROFILE = "/api/v1/me/profile", LOG = "/api/v1/me/access-log", RECOVERY = "/api/v1/tenant/ops-recovery";
const AT = "2026-11-26T00:00:00Z";
const answers: Record<string, unknown> = {
  [ME]: {
    id: "u-1", display_name: "Kim", sign_in_id: "kim@saeon", employee_id: "e-1", employee_name: "Kim", employee_number: "NB-0001", employee_org_unit: "HR",
    employee_position: "Staff", employee_grade: "Staff", employee_hire_date: "2026-11-26", employee_employment_status: "ACTIVE", employee_link_status: "LINKED", is_tenant_ops: false,
  },
  "/api/v1/auth/passkeys": [{ id: "p-1", label: "Laptop", created_at: AT, last_used_at: AT }],
  "/api/v1/auth/privacy-consent/status": { policy_version: "1", accepted: true, accepted_at: AT },
  "/api/v1/onboarding/terms": { version: "1", body: "Terms", privacy: { version: "1", title: "Privacy notice", body: "Privacy", published_on: null, policy_url: "/privacy" } },
  "/api/v1/access/me": { is_ops: true, decisions: {}, entries: [] },
};
/** The page's own reads, each with an answer that sizes something: rows, a line of a row, a link, a section. */
const own: Record<string, unknown> = {
  [PROFILE]: { employee_id: "e-1", employment_status: "ACTIVE", phone_masked: null, emergency_contacts_registered: false, emergency_contacts: [], address_masked: null, open_change_requests: [] },
  [LOG]: { next_cursor: null, items: [1, 2, 3, 4].map(n => ({ event_id: `v-${n}`, occurred_at: AT, actor_name: "Ops", actor_team: null, action: "LIST", field: null, reason_code: null, target_type: "employee" })) },
  "/api/v2/me/leave": { balance: { remaining_units: "9.5" }, requests: { items: [] } },
  "/api/v1/me/inbox-docs": { items: [{ id: "d-1", title: "2026-10", payslip_meta: null }], next_cursor: null },
  "/api/v1/onboarding/modules": [{ key: "personal_location", ready: true }],
  [RECOVERY]: { request: { id: "r-1", requested_by_name: "Lee", hold_until: AT }, state: "HOLD" },
};

let mounted: MountedGallery;
let held: Map<string, PromiseWithResolvers<void>>;
let failing: Map<string, { status: number; headers?: Record<string, string> }>;
let given: Map<string, unknown>;
let landed: string[];
beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "me-console-arrival-browser-test",
    // Tall enough for every section: only what is in view counts as a shift.
    viewport: { width: 1280, height: 2000 },
    readySelector: "[data-ready]",
    moduleCode: `
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from '@tanstack/react-router';
      import { configure } from '@console/api';
      import { loadCatalog } from '@console/i18n';
      import { cachedQueriesWithPrefix, invalidatePaths } from '/apps/web/src/lib/query.ts';
      import { queryDefaults } from '/apps/web/src/lib/react/query-defaults.ts';
      import { MePage } from '/apps/web/src/features/account/ui/me-page.tsx';
      import '/apps/web/src/app.css';

      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
      let root, client;
      window.readAgain = path => { void invalidatePaths(client, [path]); };
      window.forget = path => { for (const q of cachedQueriesWithPrefix(client, path)) client.getQueryCache().remove(q); };
      window.openAccount = keep => {
        root?.unmount();
        if (!keep) client = new QueryClient({ defaultOptions: { queries: queryDefaults } });
        root = createRoot(document.getElementById('root'));
        const top = createRootRoute();
        const account = createRoute({ getParentRoute: () => top, path: '/account', component: () => h(MePage, { locale: h('select', { id: 'acct-locale' }), singleKeys: null }) });
        const router = createRouter({ routeTree: top.addChildren([account]), history: createMemoryHistory({ initialEntries: ['/account'] }) });
        root.render(h(QueryClientProvider, { client }, h(RouterProvider, { router })));
      };
      document.getElementById('root').dataset.ready = '';
    `,
  });
  const { page } = mounted;
  await page.evaluate(recordShifts);
  await page.route(/\/api\/v\d\//, async route => {
    const path = new URL(route.request().url()).pathname;
    await held.get(path)?.promise;
    const failure = failing.get(path);
    await route.fulfill({ status: failure?.status ?? 200, headers: failure?.headers, contentType: "application/json",
      body: JSON.stringify(failure ? { error: { code: "refused", message: "refused" } } : given.get(path) ?? answers[path] ?? own[path] ?? { items: [] }) });
    landed.push(path);
  });
}, 60_000);
beforeEach(() => { held = new Map(); failing = new Map(); given = new Map(); landed = []; });
afterAll(async () => { await mounted?.close(); });

type Opened = { openAccount: (keep: boolean) => void; readAgain: (path: string) => void; forget: (path: string) => void };
/** Opens the page as after a start, or with `keep` as on a way back to it, with what was read before. */
const open = async (keep = false) => {
  await mounted.page.waitForTimeout(200);
  await mounted.page.evaluate(clearShifts);
  await mounted.page.evaluate(keep => (window as unknown as Opened).openAccount(keep), keep);
};
const readAgain = (path: string) => mounted.page.evaluate(path => (window as unknown as Opened).readAgain(path), path);
const section = (name: string) => mounted.page.getByRole("region", { name, exact: true });

test.each(Object.keys(own))("nothing on the page moves when %s answers last", async last => {
  const answer = Promise.withResolvers<void>();
  held.set(last, answer);
  await open();
  await expect.poll(() => Object.keys(own).filter(path => !landed.includes(path)), { timeout: 10_000 }).toEqual([last]);
  await mounted.page.waitForTimeout(300);
  answer.resolve();
  await dom(section(t("account.selfEdit.title")).getByRole("listitem")).toHaveCount(4);
  await dom(section(t("account.accessLog.title")).getByRole("listitem")).toHaveCount(4);
  await dom(section(t("account.privacy.section")).getByRole("link")).toHaveCount(2);
  await dom(section(t("opsRecovery.title"))).toBeVisible();
  await mounted.page.waitForTimeout(300);
  // Only Chromium records shifts; in another engine this checks the arrival alone.
  expect(await mounted.page.evaluate(() => (window.__shifts ?? []).map(shift => shift.nodes))).toEqual([]);
}, 30_000);

test("a failed read is told in its own section, and neither its wait nor its retry takes the page away", async () => {
  failing.set(PROFILE, { status: 500 }).set(LOG, { status: 403 }).set(RECOVERY, { status: 503, headers: { "Retry-After": "25" } });
  await open();
  const retry = section(t("account.selfEdit.title")).getByRole("button", { name: t("common.retry"), exact: true });
  await dom(retry).toBeVisible({ timeout: 10_000 });
  await dom(section(t("account.accessLog.title")).getByText(t("account.accessLog.refused.title"), { exact: true })).toBeVisible();
  const again = Promise.withResolvers<void>();
  held.set(PROFILE, again);
  failing.delete(PROFILE);
  await retry.click();
  await dom(retry).toHaveCount(0);
  await dom(section(t("account.profile"))).toBeVisible();
  again.resolve();
  await dom(section(t("account.selfEdit.title")).getByRole("listitem")).toHaveCount(4);
}, 30_000);

test("an account that is linked to an employee while its page is open keeps the page and what is being typed", async () => {
  given.set(ME, { ...answers[ME] as object, employee_id: null, employee_link_status: "UNLINKED" });
  await open();
  await mounted.page.getByRole("button", { name: t("account.name.edit"), exact: true }).click();
  const name = mounted.page.getByRole("dialog").getByRole("textbox");
  await name.fill("Kim L");
  const profile = Promise.withResolvers<void>();
  held.set(PROFILE, profile);
  given.clear();
  await readAgain(ME);
  await expect.poll(() => landed).toContain(LOG);
  await mounted.page.waitForTimeout(300);
  await dom(name).toHaveValue("Kim L");
  profile.resolve();
  await expect.poll(() => landed).toContain(PROFILE);
  await dom(name).toHaveValue("Kim L");
}, 30_000);

test("an account that could not be read again opens on what is known of it, not on a failure", async () => {
  await open();
  await dom(section(t("account.selfEdit.title")).getByRole("listitem")).toHaveCount(4);
  // Refused, so it is not asked again on its own.
  failing.set(ME, { status: 400 });
  await readAgain(ME);
  held.set(PROFILE, Promise.withResolvers<void>());
  await mounted.page.evaluate(path => (window as unknown as Opened).forget(path), PROFILE);
  await open(true);
  await dom(section(t("account.profile"))).toBeVisible();
  held.get(PROFILE)!.resolve();
  await dom(section(t("account.selfEdit.title")).getByRole("listitem")).toHaveCount(4);
}, 30_000);

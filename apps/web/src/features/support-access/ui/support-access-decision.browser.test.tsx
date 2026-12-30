// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect } from "@playwright/test";
import { test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { startHarness } from "../../../lib/browser-test";

const code = `
import { createElement as e } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from '@tanstack/react-router';
import { configure, session } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { SupportAccess } from '/apps/web/src/features/support-access/ui/support-access.tsx';
import { SupportAccessIndicator } from '/apps/web/src/features/support-access/ui/support-access-status.tsx';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
session.set({ access_token: 'local.' + btoa(JSON.stringify({ sub: 'admin', org: 'tenant', platform: false, roles: [], read_only: false })) + '.test', privacy_consent_accepted: true });
await loadCatalog('ko');
const root = createRootRoute();
const app = createRoute({ id: 'app', getParentRoute: () => root });
const support = createRoute({ path: '/audit/support-access', getParentRoute: () => app, component: () => e('div', null, e(SupportAccessIndicator), e(SupportAccess)) });
const router = createRouter({ routeTree: root.addChildren([app.addChildren([support])]), history: createMemoryHistory({ initialEntries: ['/audit/support-access?review=one'] }) });
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
createRoot(document.getElementById('root')).render(e(QueryClientProvider, { client }, e(RouterProvider, { router })));
`;
const AT = "2026-10-23T00:00:00Z";
const asked = {
  id: "one", operator_label: "Operator A", ticket_ref: "HELP-123", reason_code: "DIAGNOSE", reason: "Reading fault", scope: ["hr_basic"], state: "OPERATOR_APPROVED", masked: true,
  requested_duration_seconds: 1800, approved_duration_seconds: null, tenant_approved_at: null as string | null, requested_at: AT, request_expires_at: AT, expires_at: null, decisions: [], records: [],
};

test.each(["approve", "end"] as const)("the sheet stays until the answer to %s is whole, then the cursor goes to the record", async command => {
  await loadCatalog("ko");
  const h = await startHarness("support-access-decision", code);
  const { page } = h;
  try {
    let saved = false, shown = false;
    const other = Promise.withResolvers<void>();
    const before = command === "end" ? { ...asked, state: "ACTIVE", tenant_approved_at: AT } : asked;
    await page.route("**/api/v1/**", async route => {
      const path = new URL(route.request().url()).pathname;
      if (route.request().method() === "POST") { saved = true; return route.fulfill({ json: { id: "one", decision: "APPROVE" } }); }
      if (path === "/api/v1/support-sessions") { shown = saved; return route.fulfill({ json: { can_approve: true, sessions: [saved ? { ...before, state: command === "end" ? "ENDED" : before.state, tenant_approved_at: AT } : before] } }); }
      if (path === "/api/v1/support-sessions/active") {
        // The second read the save waits for answers after the list has already shown the new state.
        if (saved) await other.promise;
        return route.fulfill({ json: { can_approve: true, pending_count: 1, pending_approvals: [asked], sessions: [] } });
      }
      return route.fulfill({ json: { items: [], entries: [], is_ops: false } });
    });
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto(h.url);
    const panel = page.getByRole("complementary", { name: "HELP-123", exact: true });
    const act = t(command === "end" ? "supportAccess.end" : "supportAccess.approve");
    await panel.getByRole("button", { name: act, exact: true }).click({ timeout: 15_000 });
    const sheet = page.getByRole("dialog", { name: "HELP-123", exact: true });
    await sheet.getByRole("button", { name: act, exact: true }).click();
    // Behind the sheet the list has the decision; the sheet still names what is being sent.
    await expect.poll(() => shown).toBe(true);
    await page.evaluate(async () => { for (let i = 0; i < 6; i++) await new Promise(requestAnimationFrame); });
    await expect(sheet).toBeVisible();
    await expect(sheet.getByText(act, { exact: true }).first()).toBeVisible();
    other.resolve();
    await expect(sheet).toHaveCount(0);
    await expect(panel.getByRole("heading", { level: 2 })).toBeFocused();
  } finally {
    await h.close();
  }
}, 60_000);

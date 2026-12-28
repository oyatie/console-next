// SPDX-License-Identifier: LicenseRef-Proprietary
// Somebody who has left, in the whole application: any address leads to their own pay slips, and nothing else is asked for.
import { expect } from "@playwright/test";
import { afterEach, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../lib/gallery-browser-test";

let mounted: MountedGallery | undefined;
afterEach(async () => { await mounted?.close(); mounted = undefined; });

const meta = { attribution_month: "2026-11", period_start: "2026-11-01", period_end: "2026-11-30", pay_date: "2026-12-10", gross_won: 3_000_000, net_won: 2_900_000 };
const slip = { id: "00000000-0000-4000-8900-000000000001", kind: "payslip", title: "Pay", created_at: "2026-12-10T00:00:00Z", payslip_meta: meta };
const claims = { sub: "u", org: "o", name: "Cook One", roles: [], platform: false, read_only: false, former_until: Date.parse("2027-04-01T00:00:00+09:00") / 1000 };

async function mount(href: string, viewport = { width: 1440, height: 900 }) {
  mounted = await mountBrowserModule({
    slug: "former-shell-test", lang: "en", readySelector: "main", viewport,
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { createMemoryHistory, createRouter, RouterProvider } from '@tanstack/react-router';
      import { configure, session } from '@console/api';
      import { i18n, loadCatalog } from '@console/i18n';
      import { routeTree } from '/apps/web/src/routes/tree.ts';
      const slip = ${JSON.stringify(slip)};
      window.asked = [];
      window.fetch = async (input, init) => {
        const request = new Request(input, init), path = new URL(request.url).pathname;
        window.asked.push(request.method + ' ' + path);
        if (path === '/api/v1/me/inbox-docs') return Response.json({ items: [slip], next_cursor: null });
        if (path === '/api/v1/me/inbox-docs/' + slip.id) return Response.json({ ...slip, payload: { ...slip.payslip_meta, base_pay_won: 3000000, deductions: [{ code: 'NATIONAL_PENSION', label_ko: 'Pension', amount_won: 100000 }], total_deductions_won: 100000 } });
        if (path === '/api/v1/me/certificates') return Response.json({ items: [], next_cursor: null });
        return Response.json({ error: { code: 'former_login_limited', message: 'no' } }, { status: 403 });
      };
      i18n.set('en');
      await loadCatalog('en');
      configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
      session.set({ access_token: 'h.' + btoa(${JSON.stringify(JSON.stringify(claims))}) + '.s', token_type: 'Bearer', refresh_expires_at: '2099-01-01T00:00:00Z', requires_passkey_setup: false, privacy_consent_accepted: true });
      const router = createRouter({ routeTree, history: createMemoryHistory({ initialEntries: [${JSON.stringify(href)}] }) });
      window.router = router;
      createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) }, h(RouterProvider, { router })));
    `,
  });
  return mounted.page;
}

test.each([["a colleague's page", "/people"], ["home", "/"], ["the own account", "/account"]])("%s leads to the own pay slips, and only listed calls are made", async (_, href) => {
  const page = await mount(href);
  await expect(page.getByRole("main")).toContainText("2,900,000");
  await expect(page.locator("header").first()).toContainText("until 2027. 03. 31.");
  await expect(page.getByRole("navigation")).toHaveCount(0);
  await expect(page.getByRole("link")).toHaveCount(0);

  await page.getByRole("button", { name: "Past payslips" }).click();
  const past = page.getByRole("dialog");
  await expect(past.getByRole("button", { name: /November/ })).toBeVisible();
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Certificates" }).click();
  await expect(page.getByRole("dialog").getByRole("combobox")).toHaveValue("EXIT");

  const asked = await page.evaluate(() => (window as unknown as { asked: string[] }).asked);
  expect([...new Set(asked)].sort()).toEqual([
    "GET /api/v1/me/certificates", "GET /api/v1/me/inbox-docs", `GET /api/v1/me/inbox-docs/${slip.id}`,
  ]);
});

// SPDX-License-Identifier: LicenseRef-Proprietary
// A lost phone on the person's access tab: one step ends the old sign-in and shows the new code; a failed one changes nothing.
import { expect } from "@playwright/test";
import { afterEach, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

let mounted: MountedGallery | undefined;
afterEach(async () => { await mounted?.close(); mounted = undefined; });

const login = {
  id: "account-1", employee_id: "employee-1", display_name: "Cook One", sign_in_id: "cook@bakery", is_active: true, has_passkey: true,
  is_tenant_ops: false, roles: [], branch_ids: [], account_status: "ACTIVE", employee_link_status: "LINKED",
};

/** The access tab of Cook One's page, whose reset gets `answers` in turn (null: the server refuses). */
async function mount(over: object, answers: (object | null)[]) {
  mounted = await mountBrowserModule({
    slug: "account-reset-test", lang: "en", readySelector: "main a",
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router';
      import { configure } from '@console/api';
      import { loadCatalog } from '@console/i18n';
      import { AccountLinkContent } from '/apps/web/src/features/people/ui/account-link-content.tsx';
      const login = ${JSON.stringify({ ...login, ...over })}, answers = ${JSON.stringify(answers)};
      window.sent = [];
      window.fetch = async (input, init) => {
        const request = new Request(input, init), path = new URL(request.url).pathname;
        if (path.endsWith('/login/start')) return Response.json({ ceremony_id: 'c', expires_at: new Date(Date.now() + 6e4).toISOString(), challenge: { publicKey: { challenge: 'AA' } } });
        if (path === '/api/v1/directory/people') return Response.json({ items: [login], next_cursor: null });
        if (path === '/api/v1/users/me/employee-link') return Response.json({ attestation: null });
        if (path.startsWith('/api/v1/auth/admin/')) {
          window.sent.push({ path, body: await request.json() });
          const answer = answers.shift();
          if (!answer) return Response.json({ error: { code: 'step_up_failed', message: 'no' } }, { status: 403 });
          login.has_passkey = false;
          return Response.json(answer);
        }
        return new Response('{}', { status: 404 });
      };
      await loadCatalog('en');
      configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => ({ id: 'k' }), create: async () => null } });
      const Page = () => h('main', null, h(AccountLinkContent, { employee: { id: 'employee-1', name: 'Cook One', employee_number: 'E1' }, manage: true }));
      const router = createRouter({ routeTree: createRootRoute({ component: Page }), history: createMemoryHistory() });
      createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() }, h(RouterProvider, { router })));
    `,
  });
  return mounted.page;
}
type Sent = { path: string; body: { user_id: string; step_up: unknown } };
const sent = () => mounted!.page.evaluate(() => (window as unknown as { sent: Sent[] }).sent);
const code = { user_id: login.id, otp: "ABCDE-12345", expires_at: "2027-01-04T09:00:00+09:00", asks_birth_date: true };

test("a lost phone is one step on the person's page: who to make sure of, the new code, and what goes with it", async () => {
  const page = await mount({}, [null, code]);
  await page.getByRole("button", { name: "Reset passkeys", exact: true }).click();
  const ask = page.getByRole("dialog", { name: "Reset passkeys", exact: true });
  await expect(ask).toContainText("make sure the request really comes from Cook One");
  const commit = ask.getByRole("button", { name: "Confirm with passkey and reset passkeys" });
  await commit.click();
  await expect(ask).toContainText("Your passkey could not be verified");
  await commit.click();
  const shown = page.getByRole("dialog", { name: "Passkeys reset", exact: true });
  await expect(shown).toContainText("ABCDE-12345");
  await expect(shown).toContainText("cook@bakery");
  await expect(shown).toContainText(/date of birth/i);
  const requests = await sent();
  expect(requests).toHaveLength(2);
  expect(requests[1]).toMatchObject({ path: "/api/v1/auth/admin/credential-reset", body: { user_id: login.id, step_up: { ceremony_id: "c" } } });
  // The code went missing on the way: the same place gives another one.
  await shown.getByRole("button", { name: "Code delivered" }).click();
  await expect(page.getByRole("button", { name: "Confirm with passkey and issue one-time code" })).toBeVisible();
});

test("a login that was shut offers no code", async () => {
  const page = await mount({ is_active: false }, []);
  await expect(page.getByRole("button", { name: /unlink/i })).toBeVisible();
  await expect(page.getByRole("button", { name: /passkeys|one-time code/ })).toHaveCount(0);
});

// SPDX-License-Identifier: LicenseRef-Proprietary
// The person's access tab when a phone is lost or stolen: a new code in one step, a block that can be undone, and the link request.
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
async function mount(over: object, answers: (object | null)[], { status = "ACTIVE", waiting = [] as object[] } = {}) {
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
      let waiting = ${JSON.stringify(waiting)};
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
        if (path === '/api/v1/users/account-link-requests') return Response.json({ items: waiting });
        const [, id, act] = path.match(/^\\/api\\/v1\\/users\\/(?:account-link-requests\\/)?([\\w-]+)(?:\\/(\\w+))?$/) ?? [];
        if (id && request.method !== 'GET') {
          window.sent.push({ path, method: request.method, body: await request.json().catch(() => null) });
          if (act === 'cancel') { waiting = []; return new Response(null, { status: 204 }); }
          if (act === 'deactivate') Object.assign(login, { is_active: false, has_passkey: false, former_until: undefined, login_closed_at: '2026-12-28T00:00:00Z' });
          if (act === 'activate') Object.assign(login, { is_active: true, login_closed_at: undefined });
          if (act) return Response.json(login);
          waiting = [{ request_id: 'r1', user_id: login.id, user_name: 'Cook One', previous_employee_id: 'employee-1', employee_id: null, employee_name: null, requested_by: 'other', requester_name: 'Office Lead', requested_at: '2026-12-28T00:00:00Z' }];
          return Response.json({ ...login, account_link: waiting[0] }, { status: 202 });
        }
        return new Response('{}', { status: 404 });
      };
      await loadCatalog('en');
      configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => ({ id: 'k' }), create: async () => null } });
      const Page = () => h('main', null, h(AccountLinkContent, { employee: { id: 'employee-1', name: 'Cook One', employee_number: 'E1', status: ${JSON.stringify(status)} }, manage: true }));
      const router = createRouter({ routeTree: createRootRoute({ component: Page }), history: createMemoryHistory() });
      createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() }, h(RouterProvider, { router })));
    `,
  });
  return mounted.page;
}
type Sent = { path: string; body: { user_id: string; step_up: unknown } | null };
const sent = () => mounted!.page.evaluate(() => (window as unknown as { sent: Sent[] }).sent);
const code = { user_id: login.id, otp: "ABCDE-12345", expires_at: "2027-01-04T09:00:00+09:00", asks_birth_date: true };

test("a lost phone is one step on the person's page: who to make sure of, the new code, and what goes with it", async () => {
  const page = await mount({}, [null, code]);
  await expect(page.locator("#person-account > .grow")).toHaveText("Cook One");
  await page.getByRole("button", { name: "New phone · sign-in code", exact: true }).click();
  const ask = page.getByRole("dialog", { name: "New phone · sign-in code", exact: true });
  await expect(ask).toContainText("make sure the request really comes from Cook One");
  const commit = ask.getByRole("button", { name: "Confirm with passkey and issue sign-in code" });
  await commit.click();
  await expect(ask).toContainText("Your passkey could not be verified");
  await commit.click();
  const shown = page.getByRole("dialog", { name: "New sign-in code", exact: true });
  await expect(shown).toContainText("ABCDE-12345");
  await expect(shown).toContainText("cook@bakery");
  await expect(shown).toContainText(/date of birth/i);
  const requests = await sent();
  expect(requests).toHaveLength(2);
  expect(requests[1]).toMatchObject({ path: "/api/v1/auth/admin/credential-reset", body: { user_id: login.id, step_up: { ceremony_id: "c" } } });
  // The code went missing on the way: the same place gives another one.
  await shown.getByRole("button", { name: "Code delivered" }).click();
  await expect(page.getByRole("button", { name: "Confirm with passkey and issue sign-in code" })).toBeVisible();
});

test("another holder of the ops account whose code was lost: asked first, then a new one goes to the recovery contact and is not shown", async () => {
  const page = await mount({ is_tenant_ops: true, has_passkey: false }, [{ user_id: login.id, otp: "", expires_at: code.expires_at, delivered_to_recovery_contact: true, masked_contact: "c***@bakery.example" }]);
  // Its page may not know yet that a passkey was registered with the first code, and this ends it.
  await expect(page.locator("main")).not.toContainText("pass it on");
  await page.getByRole("button", { name: "New phone · sign-in code", exact: true }).click();
  const ask = page.getByRole("dialog", { name: "New phone · sign-in code", exact: true });
  await expect(ask).toContainText("passkeys and open sessions end for good, and a new sign-in code goes to the registered recovery contact");
  expect(await sent()).toHaveLength(0);
  await ask.getByRole("button", { name: "Confirm with passkey and issue sign-in code" }).click();
  const done = page.getByRole("dialog", { name: "New sign-in code", exact: true });
  await expect(done).toContainText("Sent the sign-in code to the registered recovery contact (c***@bakery.example)");
  await expect(done.getByRole("button", { name: "Copy" })).toHaveCount(0);
  expect((await sent()).map((r) => r.path)).toEqual(["/api/v1/auth/admin/credential-reset"]);
});

test("a stolen phone: the login is blocked after one question, says since when, and comes back only with a new code", async () => {
  const page = await mount({}, []);
  await page.getByRole("button", { name: "Block login", exact: true }).click();
  const ask = page.getByRole("dialog", { name: "Block login", exact: true });
  await ask.getByRole("button", { name: "Confirm with passkey and block login" }).click();
  await expect(ask).toHaveCount(0);
  await expect(page.locator("main")).toContainText(/Login blocked · .*2026/);
  await expect(page.getByRole("button", { name: /code/ })).toHaveCount(0);
  await page.getByRole("button", { name: "Unblock login", exact: true }).click();
  await expect(page.getByRole("button", { name: "Confirm with passkey and issue sign-in code" })).toBeVisible();
  await expect(page.locator("main")).not.toContainText("Login blocked");
  const requests = await sent();
  expect(requests.map((r) => r.path)).toEqual(["/api/v1/users/account-1/deactivate", "/api/v1/users/account-1/activate"]);
  expect(requests[0]!.body).toMatchObject({ step_up: { ceremony_id: "c" } });
});

test("somebody who left: the day the login closed, and neither a code nor an undo", async () => {
  const page = await mount({ is_active: false, has_passkey: false, login_closed_at: "2026-12-01T00:00:00Z" }, [], { status: "EXITED" });
  await expect(page.locator("main")).toContainText(/Login blocked · .*2026/);
  await expect(page.getByRole("button", { name: /login|code/i })).toHaveCount(0);
});

test("somebody who left still opens their own papers: the card says until when, and one press ends it", async () => {
  const page = await mount({ is_active: false, former_until: "2027-04-01T00:00:00+09:00" }, [], { status: "EXITED" });
  const main = page.locator("main");
  await expect(main).toContainText(/Own payslips and certificates\s*until 2027\. 03\. 31\./);
  await main.getByRole("button", { name: "End access" }).click();
  await expect(main).not.toContainText("until");
  await expect(main).toContainText("Login blocked");
  const requests = await sent();
  expect(requests).toMatchObject([{ path: "/api/v1/users/account-1/deactivate", body: { step_up: { ceremony_id: "c" } } }]);
});

test("the link is taken away from the menu, asks once, and the waiting request can be taken back", async () => {
  const page = await mount({}, []);
  await expect(page.getByRole("button", { name: /unlink/i })).toHaveCount(0);
  await page.getByRole("button", { name: "More account actions" }).click();
  await page.getByRole("menuitem", { name: "Unlink account" }).click();
  const ask = page.getByRole("dialog", { name: "Unlink account" });
  await expect(ask).toContainText("does not block the login");
  expect(await sent()).toHaveLength(0);
  await ask.getByRole("button", { name: "Confirm with a passkey and request unlinking" }).click();
  await expect(page.getByText(/Awaiting confirmation: Cook One → .* Office Lead/)).toBeVisible();
  await expect(page.getByRole("button", { name: "More account actions" })).toHaveCount(0);
  await page.getByRole("button", { name: "Cancel request" }).click();
  await expect(page.getByRole("button", { name: "More account actions" })).toBeVisible();
  expect((await sent()).map((r) => r.path)).toEqual(["/api/v1/users/account-1", "/api/v1/users/account-link-requests/r1/cancel"]);
});

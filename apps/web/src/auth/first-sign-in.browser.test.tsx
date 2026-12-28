// SPDX-License-Identifier: LicenseRef-Proprietary
// The first sign-in with a paper slip: the code box is found from the wrong button too, the code is read as written,
// a code that also asks the date of birth says so in place, and the company is named once the code is good.
import { expect } from "@playwright/test";
import { afterEach, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../lib/gallery-browser-test";

let mounted: MountedGallery | undefined;
afterEach(async () => { await mounted?.close(); mounted = undefined; });

/** The sign-in page; `redeem` answers each code in turn. */
async function mount(redeem: { status: number; body: object }[], hash = "") {
  mounted = await mountBrowserModule({
    slug: "first-sign-in-test", lang: "en", readySelector: "main",
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from '@tanstack/react-router';
      import { configure } from '@console/api';
      import { loadCatalog } from '@console/i18n';
      import { Login } from '/apps/web/src/auth/Login.tsx';
      import { SetupPasskey } from '/apps/web/src/auth/SetupPasskey.tsx';
      const answers = ${JSON.stringify(redeem)};
      history.replaceState(null, '', location.pathname + ${JSON.stringify(hash)});
      window.sent = [];
      window.fetch = async (input, init) => {
        const request = new Request(input, init), path = new URL(request.url).pathname;
        if (path.endsWith('/login/start')) return Response.json({ ceremony_id: 'c', expires_at: new Date(Date.now() + 6e4).toISOString(), challenge: { publicKey: { challenge: 'AA' } } });
        if (!path.endsWith('/otp/redeem')) return Response.json({}, { status: 404 });
        window.sent.push(await request.json());
        const { status, body } = answers.shift();
        return Response.json(body, { status });
      };
      await loadCatalog('en');
      configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null, autofill: async () => false } });
      const root = createRootRoute();
      const login = createRoute({ getParentRoute: () => root, path: '/login', component: Login });
      const setup = createRoute({ getParentRoute: () => root, path: '/setup-passkey', component: SetupPasskey });
      const router = createRouter({ routeTree: root.addChildren([login, setup]), history: createMemoryHistory({ initialEntries: ['/login'] }) });
      await router.load();
      createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) }, h(RouterProvider, { router })));
    `,
  });
  return mounted.page;
}
const sent = () => mounted!.page.evaluate(() => (window as unknown as { sent: object[] }).sent);
const refused = (status: number, code: string) => ({ status, body: { error: { code, message: code } } });
const good = { status: 200, body: { access_token: `h.${btoa(JSON.stringify({ sub: "user", org: "tenant", enrollment: true }))}.s`, token_type: "Bearer", refresh_expires_at: "2027-01-04T09:00:00Z",
  requires_passkey_setup: true, otp_expires_at: "2027-01-04T09:00:00Z", otp_reusable: true, privacy_consent_accepted: false, company_name: "Synthetic Bakery" } };

test("the ID button leads somebody without a passkey to the open code box, which reads O, I and L as digits", async () => {
  const page = await mount([refused(401, "unauthorized")]);
  const code = page.getByRole("textbox", { name: "One-time code" });
  await expect(code).toBeHidden();
  await page.getByRole("textbox", { name: "Sign-in ID" }).fill("cook@bakery");
  await page.getByRole("button", { name: "Continue with sign-in ID" }).click();
  await expect(code).toBeFocused();
  await expect(page.getByRole("main")).not.toContainText("Synthetic Bakery");
  await code.fill("abcdo-1il23");
  await code.press("Enter");
  await expect.poll(sent).toEqual([{ otp: "ABCD0-11123" }]);
});

test("a typed code that asks the date of birth says so in place; a wrong one names both, and the company comes after both are right", async () => {
  const page = await mount([refused(422, "birth_date_required"), refused(401, "unauthorized"), good]);
  await page.getByText("Sign in with a one-time code").click();
  await page.getByRole("textbox", { name: "One-time code" }).fill("ABCDE-00001");
  await page.getByRole("button", { name: "Sign in with code" }).click();
  const birth = page.getByRole("textbox", { name: "Date of birth" });
  await expect(birth).toBeFocused();
  await expect(page.getByRole("alert")).toHaveCount(0);
  await birth.fill("900307");
  await birth.press("Enter");
  await expect(page.getByRole("alert")).toContainText("Check the code and the date of birth");
  await expect(page.getByRole("main")).not.toContainText("Synthetic Bakery");
  await birth.fill("900308");
  await birth.press("Enter");
  await expect(page.getByRole("main")).toContainText("Synthetic Bakery");
  expect(await sent()).toEqual([{ otp: "ABCDE-00001" }, { otp: "ABCDE-00001", birth_date: "900307" }, { otp: "ABCDE-00001", birth_date: "900308" }]);
});

test("the slip's link fills the code in and waits only for the date of birth", async () => {
  const page = await mount([good], "#otp=ABCDE-00001&birth=1");
  await expect(page.getByRole("textbox", { name: "One-time code" })).toHaveValue("ABCDE-00001");
  await expect(page.getByRole("textbox", { name: "Date of birth" })).toBeFocused();
  expect(await page.evaluate(() => location.hash)).toBe("");
  await expect(page.getByRole("button", { name: "Sign in with code" })).toBeDisabled();
});

test("a year typed in full is taken, whole or pasted with its dashes", async () => {
  const page = await mount([good], "#otp=ABCDE-00001&birth=1");
  const birth = page.getByRole("textbox", { name: "Date of birth" });
  await birth.fill("1990030");
  await expect(page.getByRole("button", { name: "Sign in with code" })).toBeDisabled();
  await birth.fill("1990-03-07");
  await birth.press("Enter");
  await expect.poll(sent).toEqual([{ otp: "ABCDE-00001", birth_date: "900307" }]);
});

test("a used code says when it was used and whom to tell, so a stranger's sign-in is noticed", async () => {
  const page = await mount([{ status: 401, body: { error: { code: "code_used", message: "used", details: { used_at: "2026-12-28T09:05:00+09:00" } } } }], "#otp=ABCDE-00001");
  await page.getByRole("button", { name: "Sign in with code" }).click();
  await expect(page.getByRole("alert")).toContainText(/already used on .*2026.*09:05.*If that was not you, tell the person who made your account/);
  await expect(page.getByRole("alert")).not.toContainText("Check for a typing error");
});

test("a slip handed out ahead says from which day it works", async () => {
  const page = await mount([{ status: 422, body: { error: { code: "code_not_started", message: "ahead", details: { starts_at: "2027-01-04T00:00:00+09:00" } } } }], "#otp=ABCDE-00001");
  await page.getByRole("button", { name: "Sign in with code" }).click();
  await expect(page.getByRole("alert")).toContainText(/works from .*2027/);
  await expect(page.getByRole("alert")).not.toContainText("Check for a typing error");
});

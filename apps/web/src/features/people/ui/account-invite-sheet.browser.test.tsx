// SPDX-License-Identifier: LicenseRef-Proprietary
// An invite the server did not answer: the way to find out what became of it can be pressed.
import { expect } from "@playwright/test";
import { afterAll, beforeAll, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

let mounted: MountedGallery;
beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "account-invite-sheet-test", lang: "en", readySelector: '[role="dialog"]',
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router';
      import { configure } from '@console/api';
      import { loadCatalog } from '@console/i18n';
      import { InviteSheet } from '/apps/web/src/features/people/ui/account-invite-sheet.tsx';
      window.asked = [];
      window.fetch = async (input, init) => {
        const request = new Request(input, init), path = new URL(request.url).pathname;
        window.asked.push(request.method + ' ' + path);
        return request.method === 'POST' ? new Response('{}', { status: 500 }) : new Response(JSON.stringify({ items: [] }), { headers: { 'content-type': 'application/json' } });
      };
      await loadCatalog('en');
      configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
      const none = () => {};
      const root = createRootRoute({ component: () => h(InviteSheet, { onClose: none, onIssued: none, onOpenAccount: none }) });
      const router = createRouter({ routeTree: root, history: createMemoryHistory({ initialEntries: ['/'] }) });
      await router.load();
      createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() }, h(RouterProvider, { router })));
    `,
  });
}, 60_000);
afterAll(async () => { await mounted?.close(); });

test("the outcome of an unanswered invite can be checked from its sheet", async () => {
  const { page } = mounted;
  const sheet = page.getByRole("dialog");
  await sheet.getByRole("button", { name: "Invite someone who is not an employee" }).click();
  await sheet.getByRole("textbox", { name: /^Name/ }).fill("Hong");
  await sheet.getByRole("textbox", { name: /^Sign-in ID/ }).fill("hong");
  await sheet.locator(".btn--primary").click();
  const asked = () => page.evaluate(() => (window as unknown as { asked: string[] }).asked.length);
  await expect(sheet.getByText("Check whether it was recorded")).toBeVisible();
  const before = await asked();
  await sheet.getByRole("button", { name: "Check whether it was recorded" }).click({ timeout: 3_000 });
  await expect.poll(asked).toBeGreaterThan(before);
});

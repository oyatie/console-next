// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

type Labels = Record<"pay" | "clear" | "other" | "reason" | "note" | "send", string>;
let mounted: MountedGallery;
beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "profile-sheet-test",
    readySelector: "[data-ready]",
    moduleCode: `
      import { createElement } from 'react';
      import { createRoot } from 'react-dom/client';
      import { flushSync } from 'react-dom';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { loadCatalog, t } from '@console/i18n';
      import { configure } from '@console/api';
      import { commitLabel } from '/apps/web/src/ui/composer/actions.ts';
      import { ProfileSheet } from '/apps/web/src/features/people/ui/profile-sheet.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('ko'); configure({ baseUrl: location.origin });
      const root = createRoot(document.getElementById('root'));
      window.request = employment => {
        flushSync(() => root.render(createElement(QueryClientProvider, { key: Math.random(), client: new QueryClient() }, createElement(ProfileSheet, {
          d: { employee: { id: 'e-1', name: 'Synthetic', hire_date: '2026-01-02' }, employment, pending_employment: null }, mode: 'request', onClose: () => {}, onDone: () => {} }))));
        return { pay: t('profile.field.base_pay'), clear: t('profile.clear'), other: t('profile.request.kind.OTHER'), reason: t('profile.reason'), note: t('profile.note'),
          send: commitLabel({ kind: 'profile', mode: 'request', count: 1 }) };
      };
      document.body.dataset.ready = '';
    `,
  });
}, 60_000);
afterAll(async () => { await mounted?.close(); });

/** Opens a request on `employment`, answers it, and returns the labels and what is sent. */
async function open(employment: object | null) {
  const { page } = mounted;
  const sent: { payload: { changes?: object } }[] = [];
  await page.route("**/api/v1/change-requests", route => { sent.push(route.request().postDataJSON()); return route.fulfill({ status: 201, json: {} }); });
  const labels = await page.evaluate(e => (window as unknown as { request: (e: object | null) => Labels }).request(e), employment);
  return { page, labels, sent };
}

test("a pay left unreadable in a box that is gone does not hold a written request", async () => {
  const { page, labels: l, sent } = await open({ employment_type: "REGULAR", base_pay: 2_800_000 });
  await page.getByRole("radio").first().press("Space");
  await page.getByRole("textbox", { name: l.pay }).fill("3000000.5");
  await page.getByRole("radio", { name: l.other }).press("Space");
  await page.getByRole("textbox", { name: l.reason }).fill("reason");
  await page.getByRole("textbox", { name: l.note }).fill("note");
  await page.getByRole("button", { name: l.send }).click();
  await expect.poll(() => sent.length).toBe(1);
});

test("a pay typed for an employment type that was cleared again is not sent", async () => {
  const { page, labels: l, sent } = await open(null);
  await page.getByRole("radio").first().press("Space");
  await page.getByRole("textbox").first().fill("Renamed");
  await page.getByRole("radio").nth(2).press("Space");
  await page.getByRole("textbox", { name: l.pay }).fill("3000000");
  await page.getByRole("button", { name: l.clear }).click();
  await page.getByRole("textbox", { name: l.reason }).fill("reason");
  await page.getByRole("button", { name: l.send }).click();
  await expect.poll(() => sent.map(s => s.payload.changes)).toEqual([{ name: "Renamed" }]);
});

// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

type Labels = Record<"pay" | "phone" | "clear" | "other" | "reason" | "note" | "send", string>;
let mounted: MountedGallery;
beforeAll(async () => {
  await loadCatalog("ko");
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
      import { RehireSheet } from '/apps/web/src/features/people/ui/register-rehire.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('ko'); configure({ baseUrl: location.origin });
      const root = createRoot(document.getElementById('root'));
      const show = (sheet, props) => flushSync(() => root.render(createElement(QueryClientProvider, { key: Math.random(), client: new QueryClient() }, createElement(sheet, { onClose: () => {}, onDone: () => {}, ...props }))));
      window.rehire = more => show(RehireSheet, { d: { employee: { id: 'e-1', name: 'Synthetic', hire_date: '2026-01-02', exit_date: '2026-10-31' }, employment: null, ...more } });
      window.request = employment => {
        show(ProfileSheet, { d: { employee: { id: 'e-1', name: 'Synthetic', hire_date: '2026-01-02' }, employment, pending_employment: null }, mode: 'request' });
        return { pay: t('profile.field.base_pay'), phone: t('profile.field.phone'), clear: t('profile.clear'), other: t('profile.request.kind.OTHER'), reason: t('profile.reason'), note: t('profile.note'),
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

test("a phone number that is not complete is said at its field and holds the request about it, not a written one", async () => {
  const { page, labels: l, sent } = await open({ employment_type: "REGULAR", base_pay: 2_800_000 });
  await page.getByRole("radio").first().press("Space");
  const phone = page.getByRole("textbox", { name: l.phone });
  await phone.fill("0101234");
  await page.getByRole("textbox", { name: l.reason }).fill("reason");
  await page.getByRole("button", { name: l.send }).click();
  await element(phone).toHaveAttribute("aria-invalid", "true");
  expect(sent).toEqual([]);
  await phone.fill("01012345678");
  await element(phone).not.toHaveAttribute("aria-invalid", "true");
  await phone.fill("0101234");
  await page.getByRole("radio", { name: l.other }).press("Space");
  await page.getByRole("textbox", { name: l.note }).fill("note");
  await page.getByRole("button", { name: l.send }).click();
  await expect.poll(() => sent.length).toBe(1);
});

test("a rehire names a phone number that is not complete at its field", async () => {
  const { page } = mounted;
  await page.evaluate(() => (window as unknown as { rehire: () => void }).rehire());
  const phone = page.getByRole("textbox", { name: t("register.phone") });
  await phone.fill("0101234");
  await element(phone).not.toHaveAttribute("aria-invalid", "true");
  await page.getByRole("dialog").getByRole("button").last().click();
  await element(phone).toHaveAttribute("aria-invalid", "true");
  await element(phone).toHaveAccessibleDescription(t("register.err.phone"));
});

test("a rehire asks for a pay unless one is on record that this reader may not change", async () => {
  const { page } = mounted;
  const open = async (pay_editable?: boolean) => {
    await page.evaluate(d => (window as unknown as { rehire: (d: object) => void }).rehire(d), { pay_editable });
    const sheet = page.getByRole("dialog");
    await sheet.getByRole("button").last().click();
    return { box: sheet.getByRole("textbox", { name: t("register.field.pay") }), unit: sheet.getByText(t("facts.payUnit")), closed: sheet.getByText(t("facts.pay.withheld")) };
  };
  // Without the word of an earlier server the form asks, as it always did.
  for (const may of [undefined, true]) {
    const { box, unit, closed } = await open(may);
    await element(box).toHaveAttribute("aria-invalid", "true");
    await element(unit).not.toHaveCount(0);
    await element(closed).toHaveCount(0);
  }
  const { box, unit, closed } = await open(false);
  await element(closed).toBeVisible();
  // Neither asked for nor among what is still missing.
  await element(box).toHaveCount(0);
  await element(unit).toHaveCount(0);
});

test("a base pay far above the current one is asked about beside it", async () => {
  const { page, labels: l } = await open({ employment_type: "REGULAR", base_pay: "2800000.00" });
  await page.getByRole("radio").first().press("Space");
  await page.getByRole("textbox", { name: l.pay }).fill("28000000");
  await element(page.getByText(t("uiField.farAbove", { now: t("format.krw", { amount: 2_800_000 }), typed: t("format.krw", { amount: 28_000_000 }) }), { exact: true })).toBeVisible();
});

// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { expect as dom, type Locator } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

let mounted: MountedGallery;
let sheet: Locator;
let scriptAsked: boolean;
let letScriptIn: () => void;
beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "bank-account-field-browser-test",
    readySelector: "main",
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { loadCatalog } from '@console/i18n';
      import { BankAccountRow } from '/apps/web/src/features/people/ui/bank-account-field.tsx';
      await loadCatalog('ko');
      window.fetch = async () => new Response(JSON.stringify({ items: [{ code: '088', label: 'Harbour Bank' }] }), { headers: { 'content-type': 'application/json' } });
      const account = { bank_code: '088', bank_name: 'Harbour Bank', account_last4: '6789', holder_name: 'Kim Synthetic', source: 'HR', recorded_at: '2026-12-01T00:00:00Z', confirmed_at: null };
      const row = (employeeId, account) => h(BankAccountRow, { employeeId, who: 'Kim Synthetic', q: { isPending: false, error: null, data: { employee_id: employeeId, account, can_edit: true, can_confirm: false }, refetch: () => {} } });
      createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() }, h('main', null, row('person', account), row('new', null))));
    `,
  });
}, 60_000);
afterAll(() => mounted?.close());
/** The page drawn anew, its bank search held back until `letScriptIn`. */
async function open() {
  const { page } = mounted;
  const held = new Promise<void>((resolve) => { letScriptIn = resolve; });
  scriptAsked = false;
  await page.unroute("**/bank-pick.tsx*");
  await page.route("**/bank-pick.tsx*", async (route) => { scriptAsked = true; await held; return route.continue(); });
  await page.reload();
  sheet = page.getByRole("dialog", { name: t("identifiers.bank.title") });
  await dom(change()).toBeVisible();
}
beforeEach(open);

const change = () => mounted.page.getByRole("button", { name: t("identifiers.bank.change") });
const bank = () => sheet.getByRole("combobox", { name: t("identifiers.bank.bankName") });
const standIn = () => sheet.getByRole("textbox", { name: t("identifiers.bank.bankName") });
const number = () => sheet.getByRole("textbox", { name: t("identifiers.bank.number") });

test("the search is fetched while the page is idle; pressed for sooner, the form stands and nothing in it moves as the search comes", async () => {
  await dom.poll(() => scriptAsked).toBe(true);
  await change().click();
  await dom(standIn()).toHaveValue("Harbour Bank");
  await dom(standIn()).toBeFocused();
  const drawn = (field: Locator) => field.locator("..").evaluate((el) => { const { x, y, width, height } = el.getBoundingClientRect(), { borderColor } = getComputedStyle(el); return { x, y, width, height, borderColor }; });
  await mounted.page.evaluate(async () => { await document.fonts.ready; });
  const [box, below] = [await drawn(standIn()), await number().boundingBox()];
  letScriptIn();
  await dom(bank()).toHaveValue("Harbour Bank");
  await dom(bank()).toBeFocused();
  expect(await number().boundingBox()).toEqual(below);
  expect(await drawn(bank())).toEqual(box);

  await mounted.page.keyboard.press("Escape");
  await dom(sheet).toHaveCount(0);
  await dom(change()).toBeFocused();
  // By now the search is there: what is typed right after the press is not lost.
  await mounted.page.getByRole("button", { name: t("identifiers.bank.record") }).click();
  await mounted.page.keyboard.type("Har");
  await dom(bank()).toHaveValue("Har");
});

test("somebody who went on to the number keeps typing there as the search comes", async () => {
  await change().click();
  await number().pressSequentially("110");
  letScriptIn();
  await dom(bank()).toBeVisible();
  await mounted.page.keyboard.type("222");
  await dom(number()).toHaveValue("110222");
});

test("a press on the box a second before the search comes opens its list then, unless the person has gone on", async () => {
  const option = mounted.page.getByRole("option", { name: "Harbour Bank" });
  await change().click();
  // On its arrow, where the list is usually opened.
  await standIn().locator("..").locator("svg").click();
  setTimeout(letScriptIn, 1000);
  await dom(option).toBeVisible();
  await dom(bank()).toBeFocused();

  await open();
  await change().click();
  await standIn().click();
  await number().click();
  letScriptIn();
  await dom(bank()).toBeVisible();
  await dom(number()).toBeFocused();
  await dom(option).toHaveCount(0);
});

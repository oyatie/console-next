// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect as dom } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

let mounted: MountedGallery;
beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "fact-picker-test",
    viewport: { width: 900, height: 700 },
    readySelector: "dl",
    moduleCode: `
      import React from 'react'; import { createRoot } from 'react-dom/client';
      import { loadCatalog } from '@console/i18n';
      import { RosterFacts } from '/apps/web/src/features/people/ui/roster-facts.tsx';
      import { useFactPicker } from '/apps/web/src/features/people/ui/use-fact-picker.ts';
      import '/apps/web/src/app.css';
      await loadCatalog('ko');
      const facts = { residence_statuses: [], work_arrangement: null, leave_settlement_basis: null };
      window.saved = [];
      const quick = { pending: null, conflictFor: () => undefined, save: (label, next) => window.saved.push(next) };
      function Harness() {
        const [ahead, setAhead] = React.useState(false);
        window.ahead = () => setAhead(true);
        useFactPicker(ahead);
        return React.createElement('dl', null, React.createElement(RosterFacts, { facts, manage: true, quick }));
      }
      createRoot(document.getElementById('root')).render(React.createElement(Harness));
    `,
  });
}, 60_000);
afterAll(async () => { await mounted?.close(); });

const edit = () => mounted.page.getByRole("button", { name: t("uiRecord.markOf", { field: t("empCard.f.workForm"), mark: t("uiRecord.edit") }), exact: true });
const list = () => mounted.page.getByRole("combobox", { name: t("empCard.f.workForm") });
const picker = (url: URL) => url.pathname.endsWith("/server-picker.tsx");

test("the page draws without the list's code; an edit pressed before it arrives puts the keyboard in the list, a later one draws it at once", async () => {
  const { page } = mounted;
  const asked: string[] = [];
  page.on("request", request => { if (picker(new URL(request.url()))) asked.push(request.url()); });
  const held = Promise.withResolvers<void>();
  await page.route(picker, async route => { await held.promise; await route.continue(); });
  await page.reload();
  await dom(edit()).toBeVisible();
  expect(asked).toEqual([]);

  await edit().click();
  await dom(page.getByRole("status", { name: t("common.loading") })).toBeVisible();
  held.resolve();
  await dom(list()).toBeFocused();
  await page.keyboard.press("Escape");
  await dom(list()).toHaveCount(0);
  await dom(edit()).toBeFocused();

  // Fetched ahead, the press draws the list in the same frame: no placeholder in between.
  await page.unroute(picker);
  await page.reload();
  await dom(edit()).toBeVisible();
  const arrived = page.waitForResponse(response => picker(new URL(response.url())));
  await page.evaluate("window.ahead()");
  await (await arrived).finished();
  await page.waitForLoadState("networkidle");
  const drawn = await edit().evaluate((button: HTMLElement) => {
    button.click();
    return new Promise(done => requestAnimationFrame(() => done([!!document.querySelector("[role=combobox]:focus"), !!document.querySelector("[aria-busy=true]")])));
  });
  expect(drawn).toEqual([true, false]);
});

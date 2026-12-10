// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

let mounted: MountedGallery;

// The history as the org page embeds it in Console's fixed-height desktop frame, its reads already answered.
beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "org-history-frame-test",
    readySelector: "[data-pane-grid] table",
    viewport: { width: 1040, height: 720 },
    moduleCode: `
      import React from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { loadCatalog } from '@console/i18n';
      import { PageHeadingLevel, PageScope } from '/apps/web/src/ui/page/page-scope.ts';
      import { HistoryPage } from '/apps/web/src/features/org-bulk/ui/history-page.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      document.documentElement.dataset.theme = 'light';
      const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity, retry: false } } });
      const at = new Date(Date.now() - 3600_000).toISOString();
      const reads = {
        '/api/v1/org-structure/batches': { items: [{ id: 'b1', kind: 'APPLY', undoes: null, undone_by: null, undoable: true,
          actor_id: 'a1', actor_name: 'Admin', actions: ['org_unit.create'], unit_names: ['Quality'], created_at: at, units: [{ org_unit_id: 'u1', version: 1, op_index: 0 }] }] },
        '/api/v1/entity-setup/batches': { items: [] },
        '/api/v1/org-changes': { items: [] },
        '/api/v1/org-structure': { entities: [] },
      };
      const network = window.fetch;
      window.fetch = (input, init) => {
        const path = new URL(new Request(input, init).url).pathname;
        return path in reads ? Promise.resolve(Response.json(reads[path])) : network(input, init);
      };
      createRoot(document.getElementById('root')).render(
        React.createElement(QueryClientProvider, { client },
          React.createElement(PageScope.Provider, { value: { landmark: true, embedded: true } },
            React.createElement(PageHeadingLevel.Provider, { value: 2 }, React.createElement(HistoryPage)))));
    `,
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

const grid = () => mounted.page.locator("[data-pane-grid]").evaluate(el => {
  const { top, height } = el.getBoundingClientRect();
  return { top, height };
});

// The filter row is nearly full on desktop: a reset that mounted with the first filter wrapped it, and the fixed frame
// gave the list a line less, moving it down under the pointer. It wraps at 1040 px here and at 1280 px on Linux fonts.
for (const width of [1040, 1280]) {
  test(`committing a date filter at ${width} px leaves the list where it stood`, async () => {
    const { page } = mounted;
    await page.setViewportSize({ width, height: 720 });
    await page.reload();
    await element(page.locator("[data-pane-grid] table")).toBeVisible();
    await page.evaluate(() => document.fonts.ready);
    const reset = page.getByRole("button", { name: t("orgHistory.filter.reset"), exact: true });
    const actor = page.getByLabel(t("orgHistory.filter.actor"), { exact: true });
    const from = page.getByLabel(t("orgHistory.filter.from"), { exact: true });

    // Unfiltered, the reset's room is held, but nothing there is announced or reached by Tab.
    await element(reset).toHaveCount(0);
    await actor.focus();
    await page.keyboard.press("Tab");
    expect(await page.evaluate(() => document.activeElement?.textContent)).not.toBe(t("orgHistory.filter.reset"));
    const before = await grid();

    await from.fill("2020-01-01");
    await from.blur();
    await element(reset).toBeVisible();
    expect(await grid()).toEqual(before);
    await actor.focus();
    await page.keyboard.press("Tab");
    await element(reset).toBeFocused();
  });
}

// A dropped filter can come back for one render after the reset, so these read the settled filters once.
const afterReset = async () => {
  const { page } = mounted;
  await page.getByRole("button", { name: t("orgHistory.filter.reset"), exact: true }).click();
  await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
  return {
    from: await page.getByLabel(t("orgHistory.filter.from"), { exact: true }).inputValue(),
    to: await page.getByLabel(t("orgHistory.filter.to"), { exact: true }).inputValue(),
    tables: await page.locator("[data-pane-grid] table").count(),
  };
};

test("resetting the filters clears both dates, so the list comes back", async () => {
  const { page } = mounted;
  await page.reload();
  await element(page.locator("[data-pane-grid] table")).toBeVisible();
  for (const [label, date] of [["orgHistory.filter.from", "2020-01-01"], ["orgHistory.filter.to", "2020-01-02"]] as const) {
    await page.getByLabel(t(label), { exact: true }).fill(date);
    await page.getByLabel(t(label), { exact: true }).blur();
  }
  await element(page.locator("[data-pane-grid] table")).toHaveCount(0);
  expect(await afterReset()).toEqual({ from: "", to: "", tables: 1 });
});

test("resetting the filters clears an end date refused for coming before the start", async () => {
  const { page } = mounted;
  await page.reload();
  await element(page.locator("[data-pane-grid] table")).toBeVisible();
  const from = page.getByLabel(t("orgHistory.filter.from"), { exact: true });
  const to = page.getByLabel(t("orgHistory.filter.to"), { exact: true });
  await from.fill("2020-01-05");
  await from.blur();
  await to.fill("2020-01-01");
  await to.blur();
  await element(to).toHaveAttribute("aria-invalid", "true");
  expect(await afterReset()).toEqual({ from: "", to: "", tables: 1 });
});

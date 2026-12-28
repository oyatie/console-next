// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtDayShort } from "../present";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

// A renewal in its sheet, with its styles: a date commits on the press that leaves its field, so nothing a commit brings
// may move what is below it, and the limit's warning shows only past it.
type Renewal = { mountRenewal: (contractEnd: string | null) => Promise<void>; setDates: (dates: { start?: string; end?: string }) => void };
const LIMIT = "2027-12-26";
let mounted: MountedGallery;
beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "lifecycle-renewal-test",
    viewport: { width: 1440, height: 1000 },
    readySelector: "#below",
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { flushSync } from 'react-dom';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { loadCatalog } from '@console/i18n';
      import { RenewalFields } from '/apps/web/src/features/people/ui/lifecycle-renewal.tsx';
      import { fixedTermQuery } from '/apps/web/src/features/people/api.ts';
      import s from '/apps/web/src/features/people/ui/lifecycle.module.css';
      await loadCatalog('ko');
      const facts = { applies: true, cumulative_days: 301, two_year_date: '${LIMIT}', basis: 'CONTRACT_HISTORY', rule: { value: 2 }, available_exceptions: [] };
      const root = createRoot(document.getElementById('root'));
      let client, contractEnd, dates;
      const render = () => root.render(h(QueryClientProvider, { client },
        h('div', { style: { width: 'min(100%, var(--sheet-w))', padding: 'var(--space-4) var(--space-5)', boxSizing: 'border-box' } },
          h('section', { className: s.section },
            h(RenewalFields, { employeeId: 'person', contractEnd, start: dates.start, today: '2026-10-23', bounds: {}, end: dates.end,
              onEnd: () => {}, onPeriod: () => {}, onConvert: () => {}, onNoRenewal: () => {}, exceptionId: '', onException: () => {} })),
          h('p', { id: 'below' }, '·'))));
      window.mountRenewal = async (current) => {
        contractEnd = current;
        dates = { start: '', end: '' };
        client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity, retry: false } } });
        await client.fetchQuery({ ...fixedTermQuery('person'), queryFn: async () => facts });
        // The read a past-the-limit end makes, with one registered exception.
        await client.fetchQuery({ ...fixedTermQuery('person', '2028-10-28'), queryFn: async () => ({ ...facts, available_exceptions: [{ id: 'x', ground_code: 'OLDER_WORKER', basis: 'Fixed-Term Act art. 4(1)(4)', note: 'synthetic basis' }] }) });
        flushSync(render);
      };
      window.setDates = (next) => flushSync(() => { dates = { ...dates, ...next }; render(); });
      await window.mountRenewal('2026-10-28');
    `,
  });
}, 120_000);
afterAll(async () => { await mounted?.close(); });

const top = async (selector: string) => (await mounted.page.locator(selector).boundingBox())!.y;
const set = (dates: { start?: string; end?: string }) => mounted.page.evaluate((d) => (window as unknown as Renewal).setDates(d), dates);

test.each([1440, 390])("a renewal's dates commit without moving what is below them, the ways out are always there and the limit's warning shows only past it at %s px", async (width) => {
  const { page } = mounted;
  await page.setViewportSize({ width, height: 1000 });
  await page.evaluate(() => (window as unknown as Renewal).mountRenewal("2026-10-28"));
  const over = t("lifecycle.fixedTerm.over", { years: 2, date: fmtDayShort(LIMIT) });
  const rule = page.getByRole("group", { name: t("lifecycle.fixedTerm.title"), exact: true });
  const warning = rule.getByText(over, { exact: true });
  const presets = page.getByRole("group", { name: t("uiDate.presets", { label: t("lifecycle.renewal.end") }), exact: true });
  const convert = page.getByRole("button", { name: t("lifecycle.fixedTerm.convert"), exact: true });
  const exception = page.getByRole("button", { name: t("lifecycle.fixedTerm.exception"), exact: true });
  const periods = `[role="group"][aria-label="${t("lifecycle.renewal.periods")}"]`;
  const before = [await top(periods), await top("#below")];
  expect(await convert.isVisible()).toBe(true);
  expect(await presets.count()).toBe(0);
  await set({ start: "2026-10-29" });
  expect(await presets.count()).toBe(1);
  await set({ end: "2027-10-28" });
  expect([await top(periods), await top("#below")]).toEqual(before);
  expect(await warning.isVisible()).toBe(false);
  expect(await page.getByRole("status").count()).toBe(0);
  expect(await exception.count()).toBe(0);
  await warning.evaluate((node) => { (node as HTMLElement).dataset.wasHeld = ""; });
  await set({ end: "2028-10-28" });
  expect([await top(periods), await top("#below")]).toEqual(before);
  // A new status node, so a screen reader announces it as it did when the warning was inserted.
  const status = rule.getByRole("status").filter({ hasText: over });
  expect(await status.isVisible()).toBe(true);
  expect(await status.evaluate((node) => "wasHeld" in (node as HTMLElement).dataset)).toBe(false);
  expect(await convert.isVisible()).toBe(true);
  expect(await exception.isVisible()).toBe(true);
});

test.each([1440, 390])("a renewal with no current contract end keeps its end presets' place before the start is chosen at %s px", async (width) => {
  const { page } = mounted;
  await page.setViewportSize({ width, height: 1000 });
  await page.evaluate(() => (window as unknown as Renewal).mountRenewal(null));
  const before = await top("#below");
  await set({ start: "2026-10-23" });
  expect(await top("#below")).toBe(before);
});

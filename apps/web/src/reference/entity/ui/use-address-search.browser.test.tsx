// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect as dom, type Browser, type Page } from "@playwright/test";
import type { ViteDevServer } from "vite";
import { afterAll, beforeAll, expect, test } from "vitest";
import { browserEngine, openBrowserTestPage } from "../../../lib/browser-test";
import { pickerTestServer } from "../../../ui/server-picker/browser-test";

const ROAD = "123 Hanbit-ro";
let server: ViteDevServer;
let browser: Browser;
let page: Page;

beforeAll(async () => {
  server = await pickerTestServer("address-search-test", `
    import { createElement as h, useState } from 'react';
    import { createRoot } from 'react-dom/client';
    import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
    import { configure } from '@console/api';
    import { loadCatalog } from '@console/i18n';
    import { AddressField } from '/apps/web/src/ui/address-field/address-field.tsx';
    import { useAddressSearch } from '/apps/web/src/reference/entity/ui/use-address-search.ts';
    import '/apps/web/src/app.css';
    await loadCatalog('en');
    configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
    function Form() {
      const search = useAddressSearch(), [value, onChange] = useState(null);
      document.body.dataset.verified = String(value?.verified ?? false);
      return h(AddressField, { label: 'Address', required: true, value, onChange, query: search.query, onQueryChange: search.setQuery, hits: search.hits, loading: search.loading, problem: search.problem });
    }
    createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { staleTime: Infinity } } }) }, h(Form)));
  `);
  browser = await browserEngine().launch();
  page = await browser.newPage();
  // Only the whole text is answered; what is left after a letter goes is still being looked for.
  await page.route("**/api/v1/ref/address-search**", route => new URL(route.request().url()).searchParams.get("q") === ROAD
    ? route.fulfill({ json: { status: "OK", items: [{ bd_mgt_sn: "k1", road_addr_part1: ROAD, jibun_addr: "Lot 7", zip_no: "17962" }] } })
    : undefined);
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

test("Enter never takes the address found for the text before a letter was deleted", async () => {
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}address-search-test`, page.getByRole("combobox"));
  await page.getByRole("combobox").fill(ROAD);
  await dom(page.getByRole("option", { name: ROAD })).toBeVisible();
  // The cursor is set by hand: in an open list the Home key chooses the first address instead.
  await page.getByRole("combobox").evaluate((input: HTMLInputElement) => input.setSelectionRange(0, 0));
  await page.keyboard.press("Delete");
  await dom(page.getByRole("combobox")).toHaveValue(ROAD.slice(1));
  await page.keyboard.press("Enter");
  expect(await page.evaluate(() => document.body.dataset.verified), "23 Hanbit-ro was typed, 123 was not").toBe("false");

  await page.getByRole("combobox").fill(ROAD);
  await dom(page.getByRole("option", { name: ROAD })).toBeVisible();
  await page.keyboard.press("Enter");
  await dom(page.locator("body")).toHaveAttribute("data-verified", "true");
}, 30_000);

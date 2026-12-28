// SPDX-License-Identifier: LicenseRef-Proprietary
import { AxeBuilder } from "@axe-core/playwright";
import { expect as dom, type Browser, type Page } from "@playwright/test";
import type { ViteDevServer } from "vite";
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { browserEngine } from "../../lib/browser-test";
import { pickerTestServer } from "../server-picker/browser-test";

const ROAD = "12 Hanbit-ro, Pyeongtaek-si, Gyeonggi-do", TYPED = "Gyeonggi-do Pyeongtaek-si Hanbit-ro 12";
let server: ViteDevServer;
let browser: Browser;
let page: Page;

beforeAll(async () => {
  server = await pickerTestServer("address-field-test", `
    import { createElement as h, useState } from 'react';
    import { createRoot } from 'react-dom/client';
    import { loadCatalog } from '@console/i18n';
    import { AddressField } from '/apps/web/src/ui/address-field/address-field.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('en');
    function Form() {
      const [query, onQueryChange] = useState('');
      const [value, onChange] = useState(null);
      const [step, setStep] = useState(true);
      const [unavailable, setUnavailable] = useState(false);
      window.makeUnavailable = () => setUnavailable(true);
      document.body.dataset.address = JSON.stringify(value);
      return h('main', null, h('h1', null, 'Form'),
        step && h(AddressField, { label: 'Address', required: true, query, onQueryChange, value, onChange,
          problem: unavailable ? 'unavailable' : null,
          hits: query.length > 1 ? [{ key: 'k1', road: '${ROAD}', jibun: 'Lot 7', zip: '17962' }] : [] }),
        h('button', { onClick: () => setStep(x => !x) }, 'Step'),
        h('button', { onClick: () => { onChange(null); onQueryChange(''); } }, 'Clear'));
    }
    createRoot(document.getElementById('root')).render(h(Form));
  `);
  browser = await browserEngine().launch();
  page = await (await browser.newContext()).newPage();
  page.setDefaultTimeout(8_000);
}, 60_000);

afterAll(async () => { await browser?.close(); await server?.close(); });
beforeEach(async () => { await page.goto(`${server.resolvedUrls!.local[0]}address-field-test`); });

const held = () => page.evaluate(() => JSON.parse(document.body.dataset.address!) as unknown);
const search = () => page.getByRole("combobox", { name: /^Address/ });
const road = () => page.getByRole("textbox", { name: /^Road-name address/ });
const byHand = { road: TYPED, zip: "", detail: "", verified: false };

test("regression: text typed in the search goes with the person who types it by hand, and its postcode may wait", async () => {
  await search().fill(TYPED);
  await search().press("Escape");
  await page.getByRole("button", { name: "Type the address yourself" }).click();
  await dom(road()).toHaveValue(TYPED);
  await dom(road()).toBeFocused();
  await dom.poll(held).toEqual(byHand);
  await page.getByRole("textbox", { name: /^Postcode/ }).fill("17962");
  await page.getByRole("textbox", { name: /^Unit/ }).fill("3F");
  expect(await held()).toEqual({ ...byHand, zip: "17962", detail: "3F" });
  const { violations } = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"]).analyze();
  expect(violations.filter(v => v.impact === "serious" || v.impact === "critical")).toEqual([]);
}, 30_000);

test("regression: text left in the search box is the address, on this step and after a step back", async () => {
  await search().fill(TYPED);
  await search().press("Escape");
  await search().press("Tab");
  await dom(search()).toHaveValue(TYPED);
  await dom(page.getByText("Address not verified")).toBeVisible();
  expect(await held()).toEqual(byHand);
  await page.getByRole("button", { name: "Step" }).click();
  await dom(page.getByRole("combobox")).toHaveCount(0);
  await page.getByRole("button", { name: "Step" }).click();
  await dom(road()).toHaveValue(TYPED);
});

test("Enter takes the only match that says what was typed, and keeps the text where none does", async () => {
  await search().fill("12 Hanbit-ro");
  await dom(page.getByRole("option")).toHaveCount(1);
  await search().press("Enter");
  await dom.poll(held).toEqual({ key: "k1", road: ROAD, jibun: "Lot 7", zip: "17962", detail: "", verified: true });
  await page.getByRole("button", { name: "Clear" }).click();
  await search().fill(TYPED);
  await search().press("Enter");
  await dom.poll(held).toEqual(byHand);
});

test("regression: a search that stops answering keeps what is being typed, and the place in it", async () => {
  await search().fill("Gyeonggi-do");
  await page.evaluate(() => (window as unknown as { makeUnavailable: () => void }).makeUnavailable());
  await dom(road()).toHaveValue("Gyeonggi-do");
  await dom(road()).toBeFocused();
  expect(await held(), "a province alone is no address yet").toBeNull();
  await page.keyboard.press("End");
  await page.keyboard.type(" Pyeongtaek-si Hanbit-ro 12");
  expect(await held()).toEqual(byHand);
});

test("an address found stays until another takes its place, and a cleared form clears the boxes", async () => {
  await search().fill("Hanbit");
  await page.getByRole("option").first().click();
  const found = await held();
  expect(found).toMatchObject({ road: ROAD, zip: "17962", verified: true });

  await page.getByRole("button", { name: "Find address again" }).click();
  await dom(search()).toBeFocused();
  expect(await held()).toEqual(found);
  await page.getByRole("button", { name: "Type the address yourself" }).click();
  await dom(road()).toHaveValue(ROAD);
  expect(await held()).toEqual(found);
  await road().fill(TYPED);
  expect(await held()).toEqual({ ...byHand, zip: "17962" });

  await page.getByRole("button", { name: "Clear" }).click();
  await dom(road()).toHaveValue("");
  await dom(page.getByRole("textbox", { name: /^Postcode/ })).toHaveValue("");
  expect(await held()).toBeNull();
});

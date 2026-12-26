// SPDX-License-Identifier: LicenseRef-Proprietary
import { AxeBuilder } from "@axe-core/playwright";
import { chromium, expect as expectElement, type Browser, type Page } from "@playwright/test";
import type { ViteDevServer } from "vite";
import { afterAll, beforeAll, expect, test } from "vitest";
import { pickerTestServer } from "../server-picker/browser-test";

let server: ViteDevServer;
let browser: Browser;
let page: Page;

beforeAll(async () => {
  server = await pickerTestServer("path-picker-test", `
    import { createElement as h, useState } from 'react';
    import { createRoot } from 'react-dom/client';
    import { loadCatalog } from '@console/i18n';
    import { PathPicker } from '/apps/web/src/ui/path-picker/path-picker.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('en');
    function Picker() {
      const [value, onChange] = useState('');
      return h('main', { onKeyDown: e => { if (e.key === 'Escape') document.body.dataset.escaped = 'yes'; } },
        h('button', { id: 'before' }, 'Before'),
        h('section', { id: 'hidden', 'aria-hidden': true }, 'Decoration'),
        h('div', { inert: true }, h('button', { id: 'restricted' }, 'Unavailable')),
        h(PathPicker, { label: 'Place', placeholder: 'Find a place', openLabel: 'Open places', value, onChange,
          onUnknown: text => { document.body.dataset.unknown = text; },
          options: [{ id: 'hr', text: 'Company › HR', name: 'HR' }, { id: 'sales', text: 'Company › Sales', name: 'Sales' }, { id: 'abroad', text: 'Company › Sales › Abroad', name: 'Abroad' }] }),
        h('button', { id: 'after' }, 'After'));
    }
    createRoot(document.getElementById('root')).render(h(Picker));
  `);
  browser = await chromium.launch();
  page = await (await browser.newContext()).newPage();
}, 60_000);

afterAll(async () => { await browser?.close(); await server?.close(); });

test.each([1440, 390])("an open path picker exposes adjacent controls at %i px and restores restrictions on close", async width => {
  await page.setViewportSize({ width, height: 900 });
  await page.goto(`${server.resolvedUrls!.local[0]}path-picker-test`);
  const input = page.getByRole("combobox", { name: "Place", exact: true });
  await page.getByRole("button", { name: "Open places" }).click();
  await page.getByRole("option").first().waitFor();
  for (const theme of ["light", "dark"]) {
    await page.locator("html").evaluate((el, value) => { el.dataset.theme = value; }, theme);
    const { violations } = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"]).analyze();
    expect(violations.filter(v => v.impact === "serious" || v.impact === "critical")).toEqual([]);
  }
  await expectElement(page.locator("#hidden")).toHaveAttribute("aria-hidden", "true");
  await page.getByRole("option", { name: "Company › HR" }).click();
  await expectElement(input).toHaveValue("Company › HR");
  await expectElement(page.locator("#restricted").locator("..")).toHaveJSProperty("inert", true);
  await input.press("ArrowDown");
  await page.getByRole("option").first().waitFor();
  await input.press("Shift+Tab");
  await expectElement(page.locator("#before")).toBeFocused();
  await expectElement(input).toHaveAttribute("aria-expanded", "false");
}, 30_000);

test("an Escape marked as the input method's by key code 229 alone keeps the typed text and the open list; a plain Escape closes it", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}path-picker-test`);
  const input = page.getByRole("combobox", { name: "Place", exact: true });
  await input.fill("Company");
  await page.getByRole("option").first().waitFor();
  await input.dispatchEvent("keydown", { key: "Escape", keyCode: 229 });
  await expectElement(input).toHaveValue("Company");
  await expectElement(input).toHaveAttribute("aria-expanded", "true");
  await input.press("Escape");
  await expectElement(input).toHaveAttribute("aria-expanded", "false");
});

const said = (what: string) => page.evaluate(key => document.body.dataset[key], what);

test("text left in the field is the place it names, else the only one it is found in", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}path-picker-test`);
  const input = page.getByRole("combobox", { name: "Place", exact: true });
  // Found in two paths, it is the name of one.
  for (const [typed, taken] of [["sales ", "Company › Sales"], ["abr", "Company › Sales › Abroad"], ["HR", "Company › HR"]] as const) {
    await input.fill(typed);
    await page.locator("#after").focus();
    await expectElement(input).toHaveValue(taken);
    await expectElement(input).not.toHaveAttribute("aria-invalid", "true");
  }
  // Emptied, the field holds no place and says nothing is wrong.
  await input.fill("");
  await page.locator("#after").focus();
  await expectElement(page.locator("[data-form-value]")).toHaveAttribute("data-form-value", "");
  await expectElement(input).not.toHaveAttribute("aria-invalid", "true");
  expect(await said("unknown")).toBeUndefined();
});

test("text that means no one place stays, marked and told, in place of the one chosen before", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}path-picker-test`);
  const input = page.getByRole("combobox", { name: "Place", exact: true });
  for (const [typed, leave] of [["Company", "Tab"], ["Elsewhere", "Enter"], ["Company", "Control+Enter"]] as const) {
    await input.fill("HR");
    await input.press("Enter");
    await expectElement(input).toHaveValue("Company › HR");
    await input.fill(typed);
    await input.press(leave);
    await expectElement(input).toHaveAttribute("aria-invalid", "true");
    await expectElement(input).toHaveValue(typed);
    // The value is the text itself, no place.
    await expectElement(page.locator("[data-form-value]")).toHaveAttribute("data-form-value", typed);
    expect(await said("unknown")).toBe(typed);
  }
  await input.fill("Comp");
  await expectElement(input).not.toHaveAttribute("aria-invalid", "true");
  expect(await said("unknown")).toBe("");
});

test.each(["Enter", "Tab", "Control+Enter"])("a place reached with the arrows is taken, whatever the text could mean (%s)", async key => {
  await page.goto(`${server.resolvedUrls!.local[0]}path-picker-test`);
  const input = page.getByRole("combobox", { name: "Place", exact: true });
  await input.fill("Company");
  await input.press("ArrowDown");
  await input.press("ArrowDown");
  await input.press(key);
  await expectElement(input).toHaveValue("Company › Sales");
  await expectElement(input).toHaveAttribute("aria-expanded", "false");
  expect(await said("unknown")).toBeUndefined();
});

test("an Escape that closes the list drops what was typed and goes no further; the next one does", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}path-picker-test`);
  const input = page.getByRole("combobox", { name: "Place", exact: true });
  await input.fill("Company");
  await page.getByRole("option").first().waitFor();
  await input.press("Escape");
  await expectElement(input).toHaveAttribute("aria-expanded", "false");
  await expectElement(input).toHaveValue("");
  await expectElement(input).toBeFocused();
  expect(await said("escaped")).toBeUndefined();
  await input.press("Escape");
  expect(await said("escaped")).toBe("yes");
  await page.locator("#after").focus();
  await expectElement(input).toHaveAttribute("aria-expanded", "false");
  expect(await said("unknown")).toBeUndefined();
});

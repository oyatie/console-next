// SPDX-License-Identifier: LicenseRef-Proprietary
import { chromium, expect as expectElement, type Browser, type Page } from "@playwright/test";
import { afterAll, beforeAll, expect, test } from "vitest";
import type { ViteDevServer } from "vite";
import { listen, pickerTestServer } from "./browser-test";
import type { ServerPicker } from "./server-picker";

let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  server = await pickerTestServer("picker-announce", `
    import { createElement as h, useState } from 'react';
    import { createRoot } from 'react-dom/client';
    import { loadCatalog } from '@console/i18n';
    import { ServerPicker } from '/apps/web/src/ui/server-picker/server-picker.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('ko');
    function Fixture() {
      const [failed, setFailed] = useState(false);
      window.fail = () => setFailed(true);
      const results = Array.from({ length: 3 }, (_, i) => ({ id: String(i), name: 'Employee ' + i }));
      const props = { group: 'People', empty: 'No people', query: 'Employee', onQueryChange: () => {}, value: null, onChange: () => {} };
      return h('main', null,
        h(ServerPicker, { ...props, label: 'Text', options: [], readError: failed ? 'Text failed' : undefined }),
        h(ServerPicker, { ...props, label: 'Element', options: [], readError: failed ? h('span', { role: 'alert' }, 'Element failed') : undefined }),
        h(ServerPicker, { ...props, label: 'Results', options: results, readError: failed ? 'Results failed' : undefined }));
    }
    createRoot(document.getElementById('root')).render(h(Fixture));
  `);
  browser = await chromium.launch();
  page = await browser.newPage();
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

const picker = (name: string) => page.getByRole("combobox", { name, exact: true });

async function fail(open?: string) {
  await page.goto(`${server.resolvedUrls!.local[0]}picker-announce`);
  await expectElement(picker("Results")).toBeVisible();
  if (open) {
    await picker(open).press("ArrowDown");
    await expectElement(page.locator(".popover")).toHaveCount(1);
  }
  const spoken = await listen(page);
  await page.evaluate(() => (window as unknown as { fail: () => void }).fail());
  await expectElement(picker("Results")).toHaveAccessibleDescription("Results failed");
  return spoken;
}

for (const name of ["Text", "Element"]) test(`a failure that closes the open list is spoken once, in the list's place: ${name}`, async () => {
  const spoken = await fail(name);
  await expectElement(page.locator(".popover")).toHaveCount(0);
  await expectElement(page.locator(".field").filter({ has: picker(name) }).getByRole("alert")).toHaveText(`${name} failed`);
  expect((await spoken()).filter(said => said.startsWith(name))).toEqual([`${name} failed`]);
});

test("a failure that arrives with the list closed is the caller's to report, unless it is its own alert", async () => {
  const spoken = await fail();
  await expectElement(picker("Text")).toHaveAccessibleDescription("Text failed");
  await expectElement(page.locator(".field").filter({ has: picker("Text") }).getByRole("alert")).toHaveCount(0);
  expect((await spoken()).filter(said => said.includes("failed"))).toEqual(["Element failed"]);
});

test("while results remain, only the open list's header reports the failure", async () => {
  await fail();
  const live = page.getByRole("status", { includeHidden: true }).or(page.getByRole("alert", { includeHidden: true })).filter({ hasText: "Results failed" });
  await expectElement(live).toHaveCount(0);
  await picker("Results").press("ArrowDown");
  await expectElement(page.getByRole("option")).toHaveCount(3);
  await expectElement(page.locator(".popover").getByRole("status")).toHaveText("Results failed");
  await expectElement(live).toHaveCount(1);
});

test("a failure is an element or text, so a condition's false is never taken for one", () => {
  type Props = Parameters<typeof ServerPicker>[0];
  // @ts-expect-error `failed && <Message />` is false when nothing failed, and the picker would mark the field invalid.
  const read: Props["readError"] = false;
  // @ts-expect-error The pick error is read the same way.
  const pick: Props["error"] = false;
  expect([read, pick]).toEqual([false, false]);
});

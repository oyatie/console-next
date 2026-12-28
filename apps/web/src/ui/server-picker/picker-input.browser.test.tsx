// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect as element, type Browser, type Page } from "@playwright/test";
import type { ViteDevServer } from "vite";
import { afterAll, beforeAll, beforeEach, test } from "vitest";
import { browserEngine, openBrowserTestPage } from "../../lib/browser-test";
import { pickerTestServer } from "./browser-test";

let server: ViteDevServer;
let browser: Browser;
let page: Page;

beforeAll(async () => {
  // A list that answers a moment after the letters, as a server's does: until then it shows the match of the letters before.
  server = await pickerTestServer("picker-enter-test", `
    import { createElement as h, useEffect, useState } from 'react';
    import { createRoot } from 'react-dom/client';
    import { loadCatalog } from '@console/i18n';
    import { ServerPicker } from '/apps/web/src/ui/server-picker/server-picker.tsx';
    import { CodePicker } from '/apps/web/src/ui/code-picker/code-picker.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('en');
    const people = [{ id: 'kim', name: 'Kim Bora', code: 'E-1', display: 'Kim Bora · Sales' }, { id: 'lee', name: 'Lee Ari', code: 'E-2', display: 'Lee Ari · Sales' }, { id: 'park', name: 'Park Ari', code: 'E-30', display: 'Park Ari · HR' }];
    const codes = [{ code: '411', label: 'General construction' }, { code: '412', label: 'Civil works' }];
    const found = (list, q) => list.filter(o => Object.values(o).join(' ').toLowerCase().includes(q.trim().toLowerCase()));
    function App() {
      const [query, setQuery] = useState(''), [shown, setShown] = useState([]), [value, setValue] = useState(null);
      const [code, setCode] = useState(null), [codeQuery, setCodeQuery] = useState('');
      const [sent, setSent] = useState(0);
      window.answer = () => setShown(found(people, query));
      useEffect(() => { if (!location.search.includes('late')) setShown(query ? found(people, query) : []); }, [query]);
      return h('form', { onSubmit: e => { e.preventDefault(); setSent(n => n + 1); } },
        h(ServerPicker, { label: 'Person', group: 'People', empty: 'No people', query, onQueryChange: setQuery, value, onChange: setValue, options: shown, total: location.search.includes('more') ? 40 : undefined }),
        h(CodePicker, { label: 'Business', required: false, list: { title: 'Codes', loaded: true }, query: codeQuery, onQueryChange: setCodeQuery, options: codeQuery ? found(codes, codeQuery) : codes, value: code, onChange: setCode }),
        h('button', null, 'Send'), h('output', { id: 'person' }, value), h('output', { id: 'code' }, code), h('output', { id: 'sent' }, sent));
    }
    createRoot(document.getElementById('root')).render(h(App));
  `);
  browser = await browserEngine().launch();
}, 60_000);
beforeEach(async () => { await page?.close(); page = await browser.newPage(); });
afterAll(async () => { await browser?.close(); await server?.close(); });

const open = (search = "") => openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}picker-enter-test${search}`, page.getByRole("combobox", { name: "Person" }));
const type = async (label: string, text: string, options: number) => {
  await page.getByRole("combobox", { name: label }).focus();
  await page.keyboard.type(text);
  await element(page.getByRole("option")).toHaveCount(options);
};

test.each([["Person", "bora", "person", "kim"], ["Person", "e-30", "person", "park"], ["Business", "civil", "code", "412"]])("%s: Enter takes the only match for %s and does not send the form", async (label, text, holds, id) => {
  await open();
  await type(label, text, 1);
  await page.keyboard.press("Enter");
  await element(page.locator(`#${holds}`)).toHaveText(id);
  await element(page.getByRole("option")).toHaveCount(0);
  await element(page.locator("#sent")).toHaveText("0");
  await element(page.getByRole("combobox", { name: label })).toBeFocused();
});

test("Enter takes none of several matches, nor the one on top of a cut list", async () => {
  await open();
  await type("Person", "ari", 2);
  await page.keyboard.press("Enter");
  await element(page.locator("#person")).toHaveText("");
  await open("?more");
  await type("Person", "bora", 1);
  await page.keyboard.press("Enter");
  await element(page.locator("#person")).toHaveText("");
});

test("Enter never takes the match of the letters before", async () => {
  await open("?late");
  await page.getByRole("combobox", { name: "Person" }).focus();
  await page.keyboard.type("bora");
  await element(page.getByText("No people", { exact: true })).toBeVisible();
  await page.evaluate(() => (window as unknown as { answer: () => void }).answer());
  await element(page.getByRole("option", { name: "Kim Bora" })).toBeVisible();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type("lee");
  await page.keyboard.press("Enter");
  await element(page.locator("#person")).toHaveText("");
});

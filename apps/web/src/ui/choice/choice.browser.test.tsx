// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { resolve } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { createServer, type ViteDevServer } from "vite";
import { browserTestOptimizeDeps, chromium, type Browser, type Page } from "../../lib/browser-test";

let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  server = await createServer({ configFile: false, cacheDir: ".cache/choice-test", logLevel: "error", optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{ name: "choice-test", resolveId: id => id === "/choice-test.js" ? "\0choice-test" : undefined,
      load: id => id === "\0choice-test" ? `
        import { createElement, useState } from 'react'; import { createRoot } from 'react-dom/client';
        import { loadCatalog } from '@console/i18n';
        import { ChoiceField } from '/apps/web/src/ui/choice/choice-field.tsx';
        import { ChipChoice } from '/apps/web/src/ui/choice/chip-choice.tsx';
        import { GroupedChoice } from '/apps/web/src/ui/choice/grouped-choice.tsx';
        import { Checks } from '/apps/web/src/ui/choice/checks.tsx';
        import { ReasonField } from '/apps/web/src/ui/reason/reason-field.tsx';
        import { ConflictPanel } from '/apps/web/src/ui/conflict/field-conflict.tsx';
        import '/apps/web/src/app.css';
        await loadCatalog('ko');
        // A form whose text field is saved, with everything drawn beside it, as it is left.
        function Form({ kind }) {
          const [form, setForm] = useState({ day: '', pick: null });
          const [text, setText] = useState('');
          const pick = pick => setForm({ ...form, pick });
          const options = [{ value: 'theirs', label: 'First' }, { value: 'mine', label: 'Second' }];
          const props = { label: 'Pick', options, value: form.pick, onChange: pick };
          const choice = {
            ChoiceField: () => createElement(ChoiceField, { ...props, required: false }),
            ChipChoice: () => createElement(ChipChoice, props),
            GroupedChoice: () => createElement(GroupedChoice, { ...props, groups: [{ id: 'g', title: 'Group', options }] }),
            Checks: () => createElement(Checks, { label: 'Pick', items: options.map(o => ({ id: o.value, label: o.label })), value: form.pick ? [form.pick] : [], onChange: v => pick(v.at(-1) ?? null) }),
            ReasonField: () => createElement(ReasonField, { label: 'Pick', codes: options.map(o => ({ code: o.value, label: o.label })), other: '', memoMax: 10,
              value: { code: form.pick, memo: '' }, onChange: next => pick(next.code) }),
            ConflictPanel: () => createElement(ConflictPanel, { kind: 'field_conflict', conflicts: [{ field: 'f', label: 'Pick', mine: '1', current: '2', at: '' }], choices: { f: form.pick ?? undefined }, onChoose: (_, v) => pick(v) }),
          }[kind]();
          return createElement('main', null,
            createElement('input', { 'aria-label': 'Day', value: text, onChange: e => setText(e.target.value), onBlur: () => setForm({ ...form, day: text }) }),
            choice, createElement('output', null, JSON.stringify(form)));
        }
        function App() {
          const [value, onChange] = useState(null);
          const kind = new URLSearchParams(location.search).get('press');
          if (kind) return createElement(Form, { kind });
          if (location.search) return createElement(ChoiceField, { label: 'Placement', required: false, value, onChange,
            options: [{ value: 'unit', label: 'Unit', description: 'Under a workplace' }, { value: 'none', label: 'Later' }] });
          return createElement(ChoiceField, { label: '배치', required: false, look: 'chips', value, onChange,
            options: [{ value: 'unit', label: '부서' }, { value: 'site', label: '사업장 직속 · 부서 없이' }, { value: 'none', label: '나중에 배치' }] });
        }
        createRoot(document.getElementById('root')).render(createElement(App));
      ` : undefined }],
  });
  await server.listen(); browser = await chromium.launch(); page = await browser.newPage();
  await page.route(/\/choice-test(\?.*)?$/, route => route.fulfill({ contentType: "text/html", body: '<html lang="ko"><title>배치</title><div id="root"></div><script type="module" src="/choice-test.js"></script></html>' }));
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

test("chip selection reserves the checkmark without moving any option", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}choice-test`);
  const chips = page.locator("label").filter({ has: page.getByRole("radio") });
  await chips.last().waitFor();
  await page.evaluate(() => document.fonts.ready);
  const geometry = () => chips.evaluateAll(elements => elements.map(element => {
    const { x, y, width, height } = element.getBoundingClientRect();
    return { x, y, width, height };
  }));
  const before = await geometry();
  for (const chip of await chips.all()) {
    await chip.click();
    expect(await chip.getByRole("radio").isChecked()).toBe(true);
    expect(await chip.locator("svg").evaluate(element => getComputedStyle(element).visibility)).toBe("visible");
    const tick = await chip.locator("svg").boundingBox();
    expect(tick?.width ?? 0).toBeGreaterThan(0);
    expect(tick?.height ?? 0).toBeGreaterThan(0);
    const unselected = chips.filter({ has: page.getByRole("radio", { checked: false }) });
    for (const otherTick of await unselected.locator("svg").all()) {
      expect(await otherTick.isVisible()).toBe(false);
    }
    expect(await geometry()).toEqual(before);
  }
});

test("a described choice is marked by a circle, before and after it is chosen", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}choice-test?cards`);
  const card = page.locator("label").filter({ has: page.getByRole("radio") }).first();
  const mark = () => card.locator("span[aria-hidden]").evaluate(el => {
    const { width, height } = el.getBoundingClientRect();
    return { square: width === height, round: parseFloat(getComputedStyle(el).borderRadius) >= width / 2 };
  });
  expect(await mark()).toEqual({ square: true, round: true });
  await card.click();
  expect(await card.getByRole("radio").isChecked()).toBe(true);
  expect(await mark()).toEqual({ square: true, round: true });
});

test.each(["ChoiceField", "ChipChoice", "GroupedChoice", "Checks", "ReasonField", "ConflictPanel"])("%s takes a press made right after typing, and what was typed", async (kind) => {
  await page.goto(`${server.resolvedUrls!.local[0]}choice-test?press=${kind}`);
  await page.getByRole("textbox", { name: "Day" }).fill("2026-12-31");
  await page.locator("label").filter({ has: page.locator("input[value=mine]") }).click();
  expect(await page.locator("output").textContent()).toBe('{"day":"2026-12-31","pick":"mine"}');
});

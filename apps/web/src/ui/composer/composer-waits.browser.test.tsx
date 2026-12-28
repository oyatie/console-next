// SPDX-License-Identifier: LicenseRef-Proprietary
import { loadCatalog, t } from "@console/i18n";
import { expect as element, type Page } from "@playwright/test";
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "composer-waits-test",
    readySelector: "#open",
    moduleCode: `
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from '@tanstack/react-router';
      import { loadCatalog } from '@console/i18n';
      import { Check } from '/apps/web/src/ui/button/button.tsx';
      import { Checks } from '/apps/web/src/ui/choice/checks.tsx';
      import { ChoiceField } from '/apps/web/src/ui/choice/choice-field.tsx';
      import { Composer } from '/apps/web/src/ui/composer/composer.tsx';
      import { DateField } from '/apps/web/src/ui/date/date-field.tsx';
      import { Field, TextInput } from '/apps/web/src/ui/field/field.tsx';
      import { PathPicker } from '/apps/web/src/ui/path-picker/path-picker.tsx';
      import { ServerPicker } from '/apps/web/src/ui/server-picker/server-picker.tsx';
      import { UnitTarget } from '/apps/web/src/features/people/ui/transfer-target.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('ko');
      function Waits({ layout, pressed, loading }) {
        const [v, setV] = useState({ kind: null, items: [], person: null, date: '', memo: '', told: false });
        const [query, setQuery] = useState('');
        const set = patch => setV(x => ({ ...x, ...patch }));
        const ready = v.kind && v.items.length && v.person && v.date && v.memo && v.told;
        return h(Composer, { layout, loading, headingLevel: 3, commitId: 'commit', title: 'Review', action: { kind: 'appointment', mode: 'schedule' }, onClose: () => {},
          onSubmit: () => false, ...(pressed ? { missing: ready ? 0 : 1 } : { incomplete: !ready }) },
          h(ChoiceField, { label: 'Kind', required: true, options: [{ value: 'a', label: 'First' }, { value: 'b', label: 'Second' }], value: v.kind, onChange: kind => set({ kind }) }),
          h(Checks, { label: 'Items', items: [{ id: 'x', label: 'Position held' }, { id: 'y', label: 'Pay' }], value: v.items, onChange: items => set({ items }) }),
          h(ServerPicker, { label: 'Person', isRequired: true, group: 'People', empty: 'No people', query, onQueryChange: setQuery, value: v.person, onChange: person => set({ person }), options: [{ id: 'k', name: 'Kim', display: 'Kim' }] }),
          h(DateField, { label: 'Date', required: true, value: v.date, onChange: date => set({ date }), today: '2026-11-15', presets: [{ label: 'Today', date: '2026-11-15' }] }),
          h(Field, { label: 'Memo', required: true }, p => h(TextInput, { ...p, value: v.memo, onChange: e => set({ memo: e.target.value }) })),
          h(Field, { label: 'Told', required: true }, p => h(Check, { ...p, checked: v.told, onChange: told => set({ told }), children: 'The person knows' })),
          h(Field, { label: 'Extra', required: false }, p => h(TextInput, p)),
          h(Field, { label: 'Closed', required: true }, p => h(TextInput, { ...p, disabled: true })));
      }
      const team = { id: 't', name: 'Team', kind: 'TEAM', status: 'ACTIVE', headcount: 2 };
      function Places() {
        const [where, setWhere] = useState(''), [bank, setBank] = useState('');
        return h(Composer, { layout: 'inline', headingLevel: 3, commitId: 'commit', title: 'Places', action: { kind: 'appointment', mode: 'schedule' }, onSubmit: () => false, incomplete: !where || !bank },
          h(UnitTarget, { label: 'Where', units: [team], options: [{ unit: team, entity: 'Company', entityId: null, workplaceId: null, site: '' }], value: where, onChange: setWhere }),
          h(Field, { label: 'Bank', required: true }, p => h(PathPicker, { ...p, label: 'Bank name', options: [{ id: 'h', text: 'Harbour' }], value: bank, onChange: setBank, placeholder: 'Find', openLabel: 'Open' })));
      }
      function App() {
        const [shown, setShown] = useState(null);
        window.show = setShown;
        return h('main', null, h('h1', { id: 'open' }, 'Record'), shown && (shown.places ? h(Places) : h(Waits, { key: shown.layout, ...shown })));
      }
      const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory() });
      createRoot(document.getElementById('root')).render(h(RouterContextProvider, { router }, h(App)));
    `,
  });
  page = mounted.page;
  page.setDefaultTimeout(4_000);
}, 60_000);
afterAll(async () => { await mounted?.close(); });

const put = (next: unknown) => page.evaluate(v => (window as unknown as { show: (v: unknown) => void }).show(v), next);
// The form before has to be gone: closed and opened in one render, it would keep that test's answers.
const show = async (layout: string, pressed = false) => {
  await put(null);
  await element(page.locator("#commit")).toHaveCount(0);
  await put({ layout, pressed });
  await element(page.getByRole("heading", { name: "Review" })).toBeVisible();
};

// The commit is grey for as long as the form waits; its foot says for what, and the button stays where it is.
test.each([["drawer", 1440], ["drawer", 390], ["page", 1440], ["inline", 1440]] as const)("a waiting %s at %ipx names the fields it waits for", async (layout, width) => {
  await page.setViewportSize({ width, height: 900 });
  await show(layout);
  const commit = page.locator("#commit");
  const waits = (fields: string) => element(commit).toHaveAccessibleDescription(fields && t("composer.missing", { fields }));
  await waits("Kind, Items, Person, Date, Memo, Told");
  await element(page.getByRole("status").filter({ hasText: "Memo" })).toHaveCount(0);
  await page.getByText("Second", { exact: true }).click();
  await waits("Items, Person, Date, Memo, Told");
  await page.getByText("Pay", { exact: true }).click();
  await page.getByRole("combobox", { name: /^Person/ }).fill("Kim");
  await page.getByRole("option", { name: "Kim" }).click();
  await waits("Date, Memo, Told");
  await page.getByRole("button", { name: /^Today/ }).click();
  await waits("Memo, Told");
  await page.evaluate(() => document.fonts.ready);
  const before = await commit.boundingBox();
  await page.getByRole("textbox", { name: /^Memo/ }).fill("Done");
  await waits("Told");
  await page.getByText("The person knows", { exact: true }).click();
  await waits("");
  await element(commit).not.toHaveAttribute("aria-disabled", "true");
  expect(await commit.boundingBox()).toEqual(before);
});

test("what a press found missing is announced", async () => {
  await show("drawer", true);
  await element(page.getByRole("status").filter({ hasText: t("composer.missing", { fields: "Kind, Items, Person, Date, Memo, Told" }) })).toBeVisible();
});

// The label of such a picker stands outside it: over it, or tied to its box.
test("a place or a bank still to be chosen is named, and its box says that it is needed", async () => {
  await put({ places: true });
  const commit = page.locator("#commit"), box = (name: RegExp) => page.getByRole("combobox", { name });
  const waits = (fields: string) => element(commit).toHaveAccessibleDescription(fields && t("composer.missing", { fields }));
  await waits("Where, Bank");
  for (const picker of [box(/^Where/), box(/^Bank/)]) await element(picker).toHaveJSProperty("required", true);
  await box(/^Where/).fill("Team");
  await page.getByRole("option", { name: /Team/ }).click();
  await waits("Bank");
  await box(/^Bank/).fill("Harbour");
  await page.getByRole("option", { name: "Harbour" }).click();
  await waits("");
});

// A menu that opened the form keeps everything else shut until it has gone, and the lists of a form can come later.
test("a form names its fields although it was shut, or still empty, when it opened", async () => {
  const all = t("composer.missing", { fields: "Kind, Items, Person, Date, Memo, Told" }), commit = page.locator("#commit");
  await put(null);
  await page.evaluate(() => { document.querySelector("main")!.inert = true; });
  await put({ layout: "inline" });
  await commit.waitFor();
  await page.evaluate(() => { document.querySelector("main")!.inert = false; });
  await element(commit).toHaveAccessibleDescription(all);
  await put(null);
  await put({ layout: "drawer", loading: true });
  await commit.waitFor();
  await element(commit).toHaveAccessibleDescription("");
  await put({ layout: "drawer", loading: false });
  await element(commit).toHaveAccessibleDescription(all);
  await page.getByRole("checkbox").last().evaluate(told => { (told as HTMLInputElement).required = false; });
  await element(commit).toHaveAccessibleDescription(t("composer.missing", { fields: "Kind, Items, Person, Date, Memo" }));
});

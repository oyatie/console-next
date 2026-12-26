// SPDX-License-Identifier: LicenseRef-Proprietary
import { AxeBuilder } from "@axe-core/playwright";
import { expect } from "@playwright/test";
import { afterAll, beforeAll, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";
import { MASK } from "../domain/sheet-entry";

// Made-up numbers built at run time (a literal that passes its check digit could be a real person's): a citizen number,
// and an alien number carrying the citizen check digit, which is not the one an alien number takes.
const W = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5];
const withCheck = (body: string) => `${body.slice(0, 6)}-${body.slice(6)}${(11 - ([...body].reduce((n, d, i) => n + Number(d) * W[i]!, 0) % 11)) % 10}`;
const citizen = withCheck("900101123456");
const badAlien = withCheck("850315523456");

let mounted: MountedGallery;

beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "import-sheet-entry-test",
    readySelector: '[role="grid"]',
    viewport: { width: 1440, height: 900 },
    moduleCode: `
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { configure, session } from '@console/api';
      import { loadCatalog } from '@console/i18n';
      import { SheetEntry } from '/apps/web/src/features/import/ui/sheet-entry.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      const choice = (...values) => values.map((value) => ({ value, label: value + ' label' }));
      const form = {
        version: 2, locale: 'ko', filename: 'synthetic-form.xlsx', units: [],
        companies: ['Entity Alpha Ltd.', 'Entity Beta Ltd.'], workplaces: ['Head Office'],
        columns: [
          { key: 'name', label: 'Name', header: 'Name *', required: true, tier: 'required', kind: 'text', format: 'text' },
          { key: 'rrn', label: 'Registration no.', header: 'Registration no. *', required: true, tier: 'required', kind: 'identity', format: 'resident_registration_number' },
          { key: 'id_type', label: 'Identity type', header: 'Identity type', required: false, tier: 'optional', kind: 'choice', format: 'text', options: choice('RRN', 'ARC', 'NOT_ISSUED') },
          { key: 'employee_number', label: 'Employee number', header: 'Employee number', required: false, tier: 'optional', kind: 'text', format: 'text' },
          { key: 'hire_date', label: 'Hire date', header: 'Hire date *', required: true, tier: 'required', kind: 'date', format: 'iso_date' },
          { key: 'employment_type', label: 'Employment type', header: 'Employment type', required: false, tier: 'optional', kind: 'choice', format: 'text', options: choice('REGULAR', 'CONTRACT') },
          { key: 'company', label: 'Legal entity', header: 'Legal entity', required: false, tier: 'before_go_live', kind: 'company', format: 'text' },
          { key: 'workplace', label: 'Workplace', header: 'Workplace', required: false, tier: 'before_go_live', kind: 'workplace', format: 'text' },
        ],
      };
      window.fetch = async (input) => new URL(typeof input === 'string' ? input : input.url).pathname === '/api/v1/employees/import/form'
        ? new Response(JSON.stringify(form), { status: 200, headers: { 'content-type': 'application/json' } })
        : new Response('{}', { status: 404, headers: { 'content-type': 'application/json' } });
      configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
      // Signed in, so the sheet keeps its draft in this tab as it does on the import screen.
      const claims = { sub: 'subject', org: 'org', exp: Math.floor(Date.now() / 1000) + 3600 };
      session.set({ access_token: 'e30.' + btoa(JSON.stringify(claims)) + '.signature', token_type: 'Bearer' });
      const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
      function Harness() {
        const [sheet, setSheet] = useState(null);
        Object.assign(window, { sheet, setSheet });
        return h('main', null, h(SheetEntry, { sheet, onSheet: setSheet, onPreview: () => {} }));
      }
      createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client }, h(Harness)));
    `,
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

const paste = (selector: string, text: string) => mounted.page.locator(selector).click().then(() => mounted.page.locator(selector).evaluate((cell, value) => {
  const data = new DataTransfer();
  data.setData("text/plain", value);
  const event = new ClipboardEvent("paste", { bubbles: true, cancelable: true });
  Object.defineProperty(event, "clipboardData", { value: data });
  cell.dispatchEvent(event);
}, text));

/** Until it is drawn: a press before that would choose a row that goes away with it. */
const putBack = async (was: unknown) => {
  await mounted.page.evaluate((to) => (window as unknown as { setSheet: (to: unknown) => void }).setSheet(to), was);
  await expect.poll(() => mounted.page.evaluate(() => (window as unknown as { sheet: unknown }).sheet)).toEqual(was);
};

test("a click on another cell keeps what was typed, the registration number included", async () => {
  const { page } = mounted;
  const [name, identity, number] = [0, 1, 3].map((c) => page.locator(`#grid-0-${c}`));
  await name!.click();
  await page.keyboard.type("Typed Person");
  await identity!.click();
  await page.keyboard.type(citizen);
  await number!.click();
  await page.keyboard.type("0012");
  await name!.click();
  await expect(name!).toHaveText("Typed Person");
  await expect(identity!).toHaveText(MASK);
  await expect(number!).toHaveText("0012");
  for (const _ of [name, identity, number]) await page.getByRole("button", { name: t("importEntry.undo") }).click();
  await expect(name!).toHaveText("");
});

test("a double click and Enter take the option shown for a pasted name in another spelling", async () => {
  const { page } = mounted;
  const [company, workplace] = [page.locator("#grid-0-6"), page.locator("#grid-0-7")];
  await paste("#grid-0-6", "entity beta ltd.\thead office");
  await expect(workplace).toHaveText("head office");
  for (const cell of [company, workplace]) {
    await cell.click();
    await cell.dblclick();
    await page.keyboard.press("Enter");
  }
  await expect(company).toHaveText("Entity Beta Ltd.");
  await expect(workplace).toHaveText("Head Office");
  for (const _ of ["workplace", "company", "paste"]) await page.getByRole("button", { name: t("importEntry.undo") }).click();
  await expect(company).toHaveText("");
});

test("typing stays with its row when a row above it goes", async () => {
  const { page } = mounted;
  type Entry = { rows: { id: string }[] };
  const before = await page.evaluate(() => (window as unknown as { sheet: Entry }).sheet);
  await paste("#grid-0-0", ["Alpha Synthetic", "Beta Synthetic", "Gamma Synthetic"].join("\n"));
  await page.locator("#grid-1-3").click();
  await page.keyboard.type("E-1");
  await page.evaluate(() => (window as unknown as { setSheet: (next: (was: Entry) => Entry) => void }).setSheet((was) => ({ ...was, rows: was.rows.slice(1) })));
  await page.keyboard.type("02");
  await page.keyboard.press("Enter");
  await expect(page.locator("#grid-0-0")).toHaveText("Beta Synthetic");
  await expect(page.locator("#grid-0-3")).toHaveText("E-102");
  await expect(page.locator("#grid-1-3")).toHaveText("");
  await page.evaluate((was) => (window as unknown as { setSheet: (was: Entry) => void }).setSheet(was), before);
});

test("a pasted roster grows the sheet and flags exactly the bad cell: an empty hire date is fine, a bad alien check digit is not", async () => {
  const { page } = mounted;
  const grid = page.getByRole("grid", { name: t("importEntry.title") });
  await expect(grid).toHaveAttribute("aria-rowcount", "2");
  await paste("#grid-0-0", `Avery Synthetic\t${citizen}\t\tS-1\t\tREGULAR label\nBlake Synthetic\t${badAlien}\t\tS-2\t2024.03.04\t\n`);
  await expect(grid).toHaveAttribute("aria-rowcount", "4");
  await expect(grid.locator("[data-bad]")).toHaveCount(1);
  await expect(page.locator("#grid-1-1")).toHaveAttribute("data-bad", "true");
  await expect(page.locator("#grid-1-4")).toHaveText("2024-03-04");
  await expect(page.locator("#grid-0-5")).toHaveText("REGULAR label");
  await expect(page.getByRole("button", { name: t("importEntry.problems", { count: 1 }) })).toHaveAttribute("aria-pressed", "false");
  await expect(page.getByRole("button", { name: t("import.preview") })).toHaveAttribute("aria-disabled", "true");
});

test("the identity cell shows only the mask, starts empty when edited, and copies as the mask", async () => {
  const { page } = mounted;
  for (const id of ["#grid-0-1", "#grid-1-1"]) await expect(page.locator(id)).toHaveText(MASK);
  const html = await page.content();
  for (const number of [citizen, badAlien]) {
    expect(html).not.toContain(number);
    expect(html).not.toContain(number.replace("-", ""));
  }
  await page.locator("#grid-0-1").click();
  await page.keyboard.press("Enter");
  await expect(page.locator("#grid-0-1")).toHaveAttribute("data-editing", "true");
  await expect(page.locator("#grid-0-1 input")).toBeFocused();
  await expect(page.locator("#grid-0-1 input")).toHaveValue("");
  await page.keyboard.press("Escape");
  await expect(page.locator("#grid-0-1")).toHaveText(MASK);
  // Opened and left without typing, the number is kept, not erased.
  await page.locator("#grid-0-1").click();
  await page.keyboard.press("Enter");
  await page.keyboard.press("Enter");
  await expect(page.locator("#grid-0-1")).toHaveText(MASK);
  await expect(page.locator("#grid-0-1")).not.toHaveAttribute("data-bad", "true");
  await page.locator("#grid-0-1").click();
  const copied = await page.locator("#grid-0-1").evaluate((cell) => {
    const data = new DataTransfer();
    const event = new ClipboardEvent("copy", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: data });
    cell.dispatchEvent(event);
    return data.getData("text/plain");
  });
  expect(copied).toBe(MASK);
  // The draft is kept, names and all, but never a number.
  const stored = await page.evaluate(() => JSON.stringify({ ...sessionStorage, ...localStorage }));
  expect(stored).toContain("Avery Synthetic");
  expect(stored).not.toMatch(/\d{6}-?\d{7}/);
});

test("the problems filter shows only the rows the importer would refuse, and counts them", async () => {
  const { page } = mounted;
  const grid = page.getByRole("grid", { name: t("importEntry.title") });
  await page.getByRole("button", { name: t("importEntry.problems", { count: 1 }) }).click();
  await expect(grid).toHaveAttribute("aria-rowcount", "2");
  await expect(grid.getByRole("row").nth(1)).toContainText(t("importEntry.bad", { count: 1 }));
  const axe = await new AxeBuilder({ page }).include("main").withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"]).analyze();
  expect(axe.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" | ")}`)).toEqual([]);
});

test("a row fixed in place under the filter stays in view until the filter is turned off; undo takes the fix back", async () => {
  const { page } = mounted;
  const grid = page.getByRole("grid", { name: t("importEntry.title") });
  await page.locator("#grid-0-1").click();
  await page.keyboard.press("Enter");
  await page.keyboard.type(citizen);
  await page.keyboard.press("Enter");
  await expect(page.locator("[data-bad]")).toHaveCount(0);
  await expect(grid).toHaveAttribute("aria-rowcount", "2");
  await expect(page.locator("#grid-0-0")).toHaveText("Blake Synthetic");
  await expect(page.getByRole("button", { name: t("importEntry.problems", { count: 0 }) })).toHaveAttribute("aria-pressed", "true");
  await page.getByRole("button", { name: t("importEntry.all", { count: 2 }) }).click();
  await expect(grid).toHaveAttribute("aria-rowcount", "4");
  await expect(page.getByRole("button", { name: t("import.preview") })).not.toHaveAttribute("aria-disabled", "true");
  await page.locator("#grid-0-0").click();
  await page.keyboard.press("Control+z");
  await expect(page.locator("#grid-1-1")).toHaveAttribute("data-bad", "true");
  await page.getByRole("button", { name: t("importEntry.undo") }).click();
  await expect(page.getByRole("grid", { name: t("importEntry.title") })).toHaveAttribute("aria-rowcount", "2");
});

test("the legal entity column lists the tenant's legal entities, and the workplace they share is listed once", async () => {
  const { page } = mounted;
  await expect(page.getByRole("grid", { name: t("importEntry.title") }).getByRole("columnheader", { name: "Legal entity" })).toBeVisible();
  const company = page.locator("#grid-0-6");
  await company.click();
  await page.keyboard.type("Entity");
  await expect(company.getByRole("option")).toHaveText(["Entity Alpha Ltd.", "Entity Beta Ltd."]);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(company).toHaveText("Entity Beta Ltd.");
  const workplace = page.locator("#grid-0-7");
  await workplace.click();
  await page.keyboard.type("Head");
  await expect(workplace.getByRole("option")).toHaveText(["Head Office"]);
  await page.keyboard.press("Escape");
});

test("pressing Remove row again removes the row below, and the focus stays on the button", async () => {
  const { page } = mounted, remove = page.getByRole("button", { name: t("importEntry.remove") });
  const names = ["Avery Synthetic", "Briar Synthetic", "Cleo Synthetic"], first = page.locator("#grid-0-0");
  const before = await page.evaluate(() => (window as unknown as { sheet: unknown }).sheet);
  await paste("#grid-0-0", names.join("\n"));
  await first.click();
  for (const left of names.slice(1)) {
    await remove.focus();
    await page.keyboard.press("Enter");
    await expect(first).toHaveText(left);
    await expect(remove).toBeFocused();
  }
  await putBack(before);
});

test("removing the last row with a problem hands the keys to Add row, and undo works from both buttons", async () => {
  const { page } = mounted, button = (key: "add" | "remove") => page.getByRole("button", { name: t(`importEntry.${key}`) }), first = page.locator("#grid-0-0");
  const before = await page.evaluate(() => (window as unknown as { sheet: unknown }).sheet);
  await paste("#grid-0-0", "Avery Synthetic\nBriar Synthetic");
  await first.click();
  await button("remove").focus();
  await page.keyboard.press("Enter");
  await expect(first).toHaveText("Briar Synthetic");
  await page.keyboard.press("ControlOrMeta+z");
  await expect(first).toHaveText("Avery Synthetic");
  await expect(button("remove")).toBeFocused();
  await page.getByRole("button", { name: t("importEntry.problems", { count: 2 }) }).click();
  await first.click();
  await button("remove").focus();
  await page.keyboard.press("Enter");
  await expect(first).toHaveText("Briar Synthetic");
  await page.keyboard.press("Enter");
  await expect(first).toHaveCount(0);
  await expect(button("add")).toBeFocused();
  await page.keyboard.press("ControlOrMeta+z");
  await expect(first).toHaveText("Briar Synthetic");
  await page.getByRole("button", { name: t("importEntry.all", { count: 1 }) }).click();
  await putBack(before);
});

test("2,000 pasted people take one step and the grid draws only the rows in view", async () => {
  const { page } = mounted;
  const grid = page.getByRole("grid", { name: t("importEntry.title") });
  const lines = Array.from({ length: 2000 }, (_, i) => `Person ${i} Synthetic\t${withCheck(`8801011${String(i).padStart(5, "0")}`)}`);
  await paste("#grid-0-0", lines.join("\n"));
  await expect(grid).toHaveAttribute("aria-rowcount", "2002");
  await expect(page.getByRole("button", { name: t("importEntry.problems", { count: 0 }) })).toBeVisible();
  expect(await grid.getByRole("row").count()).toBeLessThan(80);
  await page.locator("#grid-0-0").click();
  await page.keyboard.press("ControlOrMeta+End");
  await expect(grid.getByRole("row").last()).toContainText("2001");
  expect(await grid.getByRole("row").count()).toBeLessThan(80);
}, 60_000);

test("a tab that refuses to keep the draft says so in place of the draft line", async () => {
  const { page } = mounted;
  await expect(page.getByText(t("importEntry.draft"))).toBeVisible();
  await page.evaluate(() => {
    Storage.prototype.setItem = () => { throw new DOMException("refused", "QuotaExceededError"); };
  });
  // The 2,000-row test left the grid at its end: a cell in view takes the edit.
  await page.locator("[role=gridcell][id^=grid-]").last().click();
  await page.keyboard.type("Casey Synthetic");
  await page.keyboard.press("Enter");
  await expect(page.getByText(t("draft.unavailable"))).toBeVisible();
  await expect(page.getByText(t("importEntry.draft"))).toHaveCount(0);
});

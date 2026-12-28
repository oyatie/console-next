// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect } from "@playwright/test";
import { afterAll, beforeAll, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

// A choice column saves what was typed unless an option was picked (arrows or a click) or the text is an option, case
// and spaces aside; a listed column, which takes nothing but its options, still takes the first one typing narrows to.
let mounted: MountedGallery;

beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "sheet-grid-choice-test",
    lang: "en",
    readySelector: '[role="grid"]',
    viewport: { width: 1280, height: 800 },
    moduleCode: `
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog } from '@console/i18n';
      import { SheetGrid } from '/apps/web/src/ui/sheet-grid/sheet-grid.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('en');
      const columns = [
        { key: 'unit', header: 'Unit', options: ['DevOps', 'Ops', 'Seoul Head Office'], cell: (row, r) => ({ label: 'Unit ' + (r + 1), value: row.unit }) },
        { key: 'team', header: 'Team', options: [String.fromCharCode(...Array.from({ length: 28 }, (_, i) => 0xac00 + 588 * (i % 19)))], cell: (row, r) => ({ label: 'Team ' + (r + 1), value: row.team ?? '' }) },
        { key: 'sex', header: 'Sex', options: ['Male', 'Female'], listed: true, cell: (row, r) => ({ label: 'Sex ' + (r + 1), value: row.sex }) },
      ];
      function Harness() {
        const [rows, setRows] = useState(() => Array.from({ length: 11 }, (_, i) => ({ id: 'r' + i, unit: { 3: 'Night Shift', 9: 'Ops', 10: 'devops' }[i] ?? '', sex: '' })));
        const [shown, setShown] = useState(['unit', 'sex']);
        window.setRows = setRows;
        window.setShown = setShown;
        return h(SheetGrid, {
          rows, rowKey: (row) => row.id, columns: columns.filter((column) => shown.includes(column.key)), leading: [], rowHeader: '#', label: 'Choices',
          tail: { header: 'Status', cell: () => ({ tone: 'same', content: '' }) },
          parsePaste: (text) => text.split('\\n').map((line) => line.split('\\t')),
          onCell: (row, column, text) => (window.writes ??= []).push([row.id, text, column]) && setRows((all) => all.map((x) => (x.id === row.id ? { ...x, [column]: text } : x))),
        });
      }
      createRoot(document.getElementById('root')).render(h('main', null, h(Harness)));
    `,
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

type Row = { id: string; unit: string; sex: string };
type Harness = { writes: [id: string, text: string, column: string][]; setRows: (next: (rows: Row[]) => Row[]) => void; setShown: (columns: string[]) => void };
/** What the grid wrote since the last look, and whose row each was. */
const written = async () => (await mounted.page.evaluate(() => ((window as unknown as Harness).writes ??= []).splice(0))).map(([id, text]) => [id, text]);
/** The list changes behind the person's back: these rows leave it, and new ones come in at the top. */
const change = (gone: string[], added: string[] = []) => mounted.page.evaluate(([ids, more]) => (window as unknown as Harness).setRows(
  (rows) => [...more!.map((id) => ({ id, unit: "", sex: "" })), ...rows.filter((row) => !ids!.includes(row.id))]), [gone, added]);
const cell = (r: number, c: number) => mounted.page.locator(`#grid-${r}-${c}`);
async function enter(r: number, c: number, text: string, ...keys: string[]) {
  await cell(r, c).click();
  await mounted.page.keyboard.type(text);
  for (const key of keys) await mounted.page.keyboard.press(key);
}

test("text a longer option contains is saved as typed", async () => {
  await enter(0, 0, "Seoul", "Enter");
  await expect(cell(0, 0)).toHaveText("Seoul");
});

test("text that is an option, case and spaces aside, saves that option rather than the first that contains it", async () => {
  await enter(1, 0, "Ops", "Enter");
  await expect(cell(1, 0)).toHaveText("Ops");
  await enter(2, 0, " o PS", "Enter");
  await expect(cell(2, 0)).toHaveText("Ops");
});

test("a cell opened and left untouched keeps what it holds, an unlisted name or nothing", async () => {
  await cell(3, 0).click();
  await mounted.page.keyboard.press("Enter");
  await expect(cell(3, 0)).toHaveAttribute("data-editing", "true");
  await mounted.page.keyboard.press("Enter");
  await expect(cell(3, 0)).toHaveText("Night Shift");
  await cell(4, 0).click();
  await mounted.page.keyboard.press("Enter");
  await mounted.page.keyboard.press("Tab");
  await expect(cell(4, 0)).toHaveText("");
});

test("nothing is offered as chosen until an arrow picks it, and Enter saves the pick", async () => {
  await enter(5, 0, "Op");
  await expect(cell(5, 0).getByRole("option")).toHaveCount(2);
  await expect(cell(5, 0).locator('[role="option"][aria-selected="true"]')).toHaveCount(0);
  await expect(cell(5, 0).getByRole("combobox")).not.toHaveAttribute("aria-activedescendant");
  await mounted.page.keyboard.press("ArrowDown");
  await expect(cell(5, 0).getByRole("option", { selected: true })).toHaveText("DevOps");
  await mounted.page.keyboard.press("Enter");
  await expect(cell(5, 0)).toHaveText("DevOps");
});

test("a click on an option saves it, not the text typed before it", async () => {
  await enter(6, 0, "Op");
  await cell(6, 0).getByRole("option", { name: "DevOps" }).click();
  await expect(cell(6, 0)).toHaveText("DevOps");
  await expect(cell(6, 0)).not.toHaveAttribute("data-editing", "true");
  await expect(cell(6, 0).locator("input")).toBeFocused();
});

test("a listed column takes the option the text matches, else the first it narrows to", async () => {
  await enter(7, 1, "male", "Enter");
  await expect(cell(7, 1)).toHaveText("Male");
  await enter(8, 1, "fe", "Enter");
  await expect(cell(8, 1)).toHaveText("Female");
});

test("a cell that holds an option opens on it, Enter keeps it, and the arrows move on from it", async () => {
  await cell(9, 0).click();
  await mounted.page.keyboard.press("Enter");
  await expect(cell(9, 0).getByRole("option", { selected: true })).toHaveText("Ops");
  await mounted.page.keyboard.press("Enter");
  await expect(cell(9, 0)).toHaveText("Ops");
  await cell(9, 0).click();
  await mounted.page.keyboard.press("Enter");
  await mounted.page.keyboard.press("ArrowDown");
  await mounted.page.keyboard.press("Enter");
  await expect(cell(9, 0)).toHaveText("Seoul Head Office");
});

test("a cell only opened writes nothing, but Enter takes the option the list shows for its text", async () => {
  const { page } = mounted;
  const writes = async () => (await written()).map(([, text]) => text);
  const elsewhere = () => cell(8, 1).click();
  const [enterKey, tab] = ["Enter", "Tab"].map((key) => () => page.keyboard.press(key));
  await writes();
  // A name that is no option, and one that is: the same text again is no change.
  for (const [r, text] of [[3, "Night Shift"], [9, "Seoul Head Office"]] as const) for (const leave of [enterKey!, tab!, elsewhere]) {
    await cell(r, 0).dblclick();
    await expect(cell(r, 0).locator("input")).toHaveValue(text);
    await leave();
    await expect(cell(r, 0)).toHaveText(text);
  }
  expect(await writes()).toEqual([]);
  await cell(10, 0).dblclick();
  await elsewhere();
  expect(await writes()).toEqual([]);
  await cell(10, 0).dblclick();
  await page.keyboard.press("Enter");
  await expect(cell(10, 0)).toHaveText("DevOps");
  expect(await writes()).toEqual(["DevOps"]);
});

test("typing stays with its row when rows above it leave or come, however many", async () => {
  const { page } = mounted, open = page.locator("[data-editing] input");
  await written();
  await cell(5, 0).click();
  await page.keyboard.type("Wel");
  await change(["r2"]);
  await expect(cell(4, 0).locator("input")).toBeFocused();
  await page.keyboard.type("d");
  await change([], ["new"]);
  await page.keyboard.type("e");
  await change([], Array.from({ length: 60 }, (_, i) => `more${i}`));
  await expect(open).toBeFocused();
  await page.keyboard.type("r");
  await expect(open).toHaveValue("Welder");
  await expect(open).toBeInViewport();
  await page.keyboard.press("Enter");
  expect(await written()).toEqual([["r5", "Welder"]]);
  // The next cell down is the next row's.
  await page.keyboard.type("Cook");
  await page.keyboard.press("Enter");
  expect(await written()).toEqual([["r6", "Cook"]]);
  await change(["new", ...Array.from({ length: 60 }, (_, i) => `more${i}`)]);
});

test("a row that leaves the list while it is typed in stays until its cell is left, and no other row gets the text", async () => {
  const { page } = mounted;
  // Asked of the list, not counted on the page, which may still be drawing the rows the test before took away.
  const before = await page.evaluate(() => new Promise<number>((done) => (window as unknown as Harness).setRows((all) => (done(all.length), all))));
  for (const leave of [() => page.keyboard.press("Enter"), () => cell(0, 1).click()]) {
    const id = await page.evaluate(() => new Promise<string>((done) => (window as unknown as Harness).setRows((all) => (done(all[3]!.id), all))));
    await cell(3, 0).click();
    await page.keyboard.type("Wel");
    await change([id]);
    await page.keyboard.type("der");
    await expect(cell(3, 0).locator("input")).toHaveValue("Welder");
    await leave();
    expect(await written()).toEqual([[id, "Welder"]]);
    await expect(page.locator("[data-editing]")).toHaveCount(0);
  }
  await expect(page.getByRole("rowheader")).toHaveCount(before - 2);
});

test("a column taken away while its cell is typed in stays until the cell is left, and no other column gets the text", async () => {
  const { page } = mounted, show = (...columns: string[]) => page.evaluate((keys) => (window as unknown as Harness).setShown(keys), columns);
  const id = await page.evaluate(() => new Promise<string>((done) => (window as unknown as Harness).setRows((all) => (done(all[2]!.id), all))));
  await cell(2, 0).click();
  await page.keyboard.type("Wel");
  await show("sex");
  await page.keyboard.type("der");
  await page.keyboard.press("Enter");
  expect(await page.evaluate(() => (window as unknown as Harness).writes.splice(0))).toEqual([[id, "Welder", "unit"]]);
  await expect(page.getByRole("columnheader", { name: "Unit" })).toHaveCount(0);
  await show("unit", "sex");
  await expect(cell(2, 0)).toHaveText("Welder");
});

test("when the row of a cell only stood on leaves, the next letters go to nobody until a cell is chosen", async () => {
  const { page } = mounted, ids = () => page.evaluate(() => new Promise<string[]>((done) => (window as unknown as Harness).setRows((all) => (done(all.map((row) => row.id)), all))));
  const [, , left, next] = await ids();
  await cell(2, 0).click();
  await change([left!]);
  await expect(page.getByRole("grid")).toBeFocused();
  await page.keyboard.type("Cook");
  await page.keyboard.press("Delete");
  expect(await written()).toEqual([]);
  await page.keyboard.press("ArrowDown");
  await expect(cell(2, 0).locator("input")).toBeFocused();
  await page.keyboard.type("Cook");
  await page.keyboard.press("Enter");
  expect(await written()).toEqual([[next, "Cook"]]);
});

/** The first letters of the long option. */
const syllables = [0, 1, 2].map((n) => String.fromCharCode(0xac00 + 588 * n));

test("Korean typed beside a long option of a narrow column is kept as it was typed", async () => {
  const { page } = mounted, show = (...columns: string[]) => page.evaluate((keys) => (window as unknown as Harness).setShown(keys), columns);
  const ime = page.context().browser()!.browserType().name() === "chromium" ? await page.context().newCDPSession(page) : null;
  // Above the phone's width, where a column does not grow with what it shows.
  await page.setViewportSize({ width: 820, height: 800 });
  await show("unit", "team", "sex");
  const id = await page.evaluate(() => new Promise<string>((done) => (window as unknown as Harness).setRows((all) => (done(all[1]!.id), all))));
  // The option begins with them, so the list stays open beside the text.
  await cell(1, 1).click();
  for (const text of syllables) {
    await ime?.send("Input.imeSetComposition", { text, selectionStart: 1, selectionEnd: 1 });
    await page.keyboard.insertText(text);
  }
  await expect(cell(1, 1).locator("input")).toHaveValue(syllables.join(""));
  await expect(cell(1, 1).getByRole("option")).toHaveCount(1);
  await page.keyboard.press("Enter");
  expect(await written()).toEqual([[id, syllables.join("")]]);
  await show("unit", "sex");
  await page.setViewportSize({ width: 1280, height: 800 });
});

test("a long option ends with its cell: a press on the next cell saves what was typed and goes there, and the open cell passes under the head", async () => {
  const { page } = mounted, show = (...columns: string[]) => page.evaluate((keys) => (window as unknown as Harness).setShown(keys), columns);
  await page.setViewportSize({ width: 820, height: 240 });
  await show("unit", "team", "sex");
  // Enough of them to scroll, however many the tests before left.
  await change([], Array.from({ length: 12 }, (_, i) => `more-${i}`));
  const id = await page.evaluate(() => new Promise<string>((done) => (window as unknown as Harness).setRows((all) => (done(all[1]!.id), all))));
  const first = syllables[0]!;
  await cell(1, 1).click();
  await page.keyboard.insertText(first);
  await expect(cell(1, 1).getByRole("option")).toHaveCount(1);
  // The head stays at the top while the rows pass: what stands there is the head, whatever the cell below it shows.
  const over = await page.evaluate(() => {
    const open = document.getElementById("grid-1-1")!, head = document.querySelector("[role=columnheader]")!;
    window.scrollBy(0, open.getBoundingClientRect().top - head.getBoundingClientRect().top - 4);
    const { left, top, width } = open.getBoundingClientRect();
    return { under: top < head.getBoundingClientRect().bottom - 6, role: document.elementFromPoint(left + width / 2, top + 6)?.closest("[role]")?.getAttribute("role") };
  });
  expect(over).toEqual({ under: true, role: "columnheader" });
  await page.evaluate(() => window.scrollTo(0, 0));
  await cell(1, 2).click();
  expect(await written()).toEqual([[id, first]]);
  await expect(cell(1, 2).locator("input")).toBeFocused();
  await show("unit", "sex");
  await page.setViewportSize({ width: 1280, height: 800 });
});

test.each([1280, 720, 390])("the table keeps its width while somebody types beside a long option, at %d px", async (width) => {
  const { page } = mounted, show = (...columns: string[]) => page.evaluate((keys) => (window as unknown as Harness).setShown(keys), columns);
  await page.setViewportSize({ width, height: 800 });
  await show("unit", "team", "sex");
  const wide = () => page.getByRole("grid").evaluate((e) => e.scrollWidth);
  await cell(1, 0).click();
  const before = await wide();
  await cell(1, 1).click();
  await page.keyboard.insertText(syllables[0]!);
  await expect(cell(1, 1).getByRole("option")).toHaveCount(1);
  expect(await wide()).toBe(before);
  await page.keyboard.press("Escape");
  expect(await written()).toEqual([]);
  await show("unit", "sex");
  await page.setViewportSize({ width: 1280, height: 800 });
});

test("on a phone a press on the next cell saves a long text and goes there, and the table stays as wide as it was", async () => {
  const { page } = mounted, show = (...columns: string[]) => page.evaluate((keys) => (window as unknown as Harness).setShown(keys), columns);
  await page.setViewportSize({ width: 390, height: 800 });
  await show("unit", "team", "sex");
  const id = await page.evaluate(() => new Promise<string>((done) => (window as unknown as Harness).setRows((all) => (done(all[1]!.id), all)))), long = "Department ".repeat(6).trim();
  const wide = () => page.getByRole("grid").evaluate((e) => e.scrollWidth), before = await wide();
  await cell(1, 1).click();
  await page.keyboard.insertText(long);
  await cell(1, 2).click();
  expect(await written()).toEqual([[id, long]]);
  await expect(cell(1, 2).locator("input")).toBeFocused();
  expect(await wide()).toBe(before);
  await show("unit", "sex");
  await page.setViewportSize({ width: 1280, height: 800 });
});

test("Korean text still being composed stays with its row when the list changes", async () => {
  const { page } = mounted;
  if (page.context().browser()!.browserType().name() !== "chromium") return;
  const ime = await page.context().newCDPSession(page);
  // As an input method builds them: a syllable, the same with its last consonant, and a second one after it.
  const syllable = (first: number, vowel: number, last = 0) => String.fromCharCode(0xac00 + (first * 21 + vowel) * 28 + last);
  const syllables = [syllable(0, 0), syllable(0, 0, 4), syllable(0, 0, 4) + syllable(18, 8)];
  const compose = (text: string) => ime.send("Input.imeSetComposition", { text, selectionStart: text.length, selectionEnd: text.length });
  const id = await page.evaluate(() => new Promise<string>((done) => (window as unknown as Harness).setRows((all) => (done(all[4]!.id), all))));
  await cell(4, 0).click();
  await compose(syllables[0]!);
  await change([], ["above"]);
  await compose(syllables[1]!);
  await change([id]);
  await compose(syllables[2]!);
  await ime.send("Input.insertText", { text: syllables[2]! });
  await page.keyboard.press("Enter");
  expect(await written()).toEqual([[id, syllables[2]]]);
});

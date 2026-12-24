// SPDX-License-Identifier: LicenseRef-Proprietary
// Whose cell takes the next letter, where the focus is, and what becomes of typed text: for every state the grid can be
// in and everything that can happen to it. A pair that cannot happen says why. Undo, redo, Remove row and Add row are the
// caller's: to the grid they are a row that leaves or returns and a cell that is asked for.
import { expect } from "@playwright/test";
import { afterAll, beforeAll, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;
beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "sheet-grid-keys-test",
    lang: "en",
    readySelector: '[role="grid"]',
    viewport: { width: 1280, height: 800 },
    moduleCode: `
      import { createElement as h, useRef, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog } from '@console/i18n';
      import { SheetGrid } from '/apps/web/src/ui/sheet-grid/sheet-grid.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('en');
      const row = (id) => ({ id, unit: '', note: '' });
      const column = (key) => ({ key, header: key, cell: (x) => ({ label: x.id + '.' + key, value: x[key], invalid: x.id === 'r8' && key === 'unit' }) });
      function Sheet() {
        const [rows, setRows] = useState(() => Array.from({ length: 10 }, (_, i) => row('r' + i)));
        const [keys, setKeys] = useState(['unit', 'note']);
        const [cell, setCell] = useState(null);
        const handleRef = useRef(null);
        Object.assign(window, { setKeys, setCell,
          takeKeys: () => handleRef.current.focus(),
          leave: (...ids) => setRows((all) => all.filter((x) => !ids.includes(x.id))),
          enter: (id, at) => setRows((all) => all.toSpliced(at, 0, row(id))) });
        return h('main', null,
          h(SheetGrid, {
            handleRef, rows, rowKey: (x) => x.id, columns: keys.map(column), leading: [], rowHeader: '#', label: 'People', activeCell: cell, onActiveChange: setCell,
            tail: { header: 'Status', cell: () => ({ tone: 'same', content: '' }) }, parsePaste: (text) => text.split('\\n').map((line) => line.split('\\t')),
            onCell: (x, key, text) => (window.said.push(x.id + '.' + key + '=' + text), setRows((all) => all.map((y) => (y.id === x.id ? { ...y, [key]: text } : y)))),
            // Two lines stand for a sheet that names its people, one value for a block that names nobody.
            onPaste: (block, box) => (window.said.push('paste at ' + (box ? rows[box.top].id + '.' + keys[box.left] : 'no cell')), box || block.length > 1 ? undefined : false),
          }),
          h('input', { id: 'outside', 'aria-label': 'outside' }));
      }
      const root = createRoot(document.getElementById('root'));
      window.fresh = (n) => (window.said = [], root.render(h(Sheet, { key: n })));
      window.fresh(0);
    `,
  });
  mounted.page.setDefaultTimeout(4_000);
}, 60_000);
afterAll(async () => {
  await mounted?.close();
});

type Sheet = {
  said: string[]; fresh: (n: number) => void; leave: (...ids: string[]) => void; enter: (id: string, at: number) => void;
  takeKeys: () => void; setKeys: (keys: string[]) => void; setCell: (cell: { row: string; col: string } | null) => void;
};
const press = (...keys: string[]) => keys.reduce((done, key) => done.then(() => mounted.page.keyboard.press(key)), Promise.resolve());
const cell = (label: string) => mounted.page.getByRole("gridcell", { name: label, exact: true });
/** Runs in the page, and lets it draw. */
const inPage = async (run: (sheet: Sheet) => unknown) => {
  await mounted.page.evaluate(`(async () => { await (${run.toString()})(window); await new Promise(requestAnimationFrame); })()`);
};
/** As a browser does when the person goes to another window: a blur, though the element stays the document's active one. */
const away = () => inPage(() => ["blur", "focusout"].forEach((type) => document.activeElement!.dispatchEvent(new FocusEvent(type, { bubbles: type === "focusout" }))));
const back = () => inPage(() => ["focus", "focusin"].forEach((type) => document.activeElement!.dispatchEvent(new FocusEvent(type, { bubbles: type === "focusin" }))));
const pasted = (text: string) => mounted.page.evaluate((value) => {
  const data = new DataTransfer(), event = new ClipboardEvent("paste", { bubbles: true, cancelable: true });
  data.setData("text/plain", value);
  Object.defineProperty(event, "clipboardData", { value: data });
  // A paste goes where the text selection is: in a field, or nowhere in particular.
  const at = document.activeElement!;
  (at.tagName === "INPUT" ? at : document.body).dispatchEvent(event);
}, text);

const STATES = {
  "a cell chosen": () => cell("r4.unit").click(),
  "a cell open": async () => {
    await cell("r4.unit").click();
    await mounted.page.keyboard.type("Ab");
  },
  "a cell open whose row left": async () => {
    await STATES["a cell open"]();
    await inPage((sheet) => sheet.leave("r4"));
  },
  "no cell, its row left": async () => {
    await STATES["a cell chosen"]();
    await inPage((sheet) => sheet.leave("r4"));
  },
  "focus outside": async () => {
    await STATES["a cell chosen"]();
    await mounted.page.locator("#outside").focus();
  },
} satisfies Record<string, () => Promise<void>>;

const EVENTS = {
  "its row leaves": () => inPage((sheet) => sheet.leave("r4")),
  "its row returns": () => inPage((sheet) => sheet.enter("r4", 4)),
  "a row above leaves": () => inPage((sheet) => sheet.leave("r1")),
  "a row above enters": () => inPage((sheet) => sheet.enter("new", 1)),
  "several rows leave within a frame": () => inPage(async (sheet) => {
    sheet.leave("r0");
    await new Promise(requestAnimationFrame);
    sheet.leave("r1");
    await Promise.resolve();
    sheet.leave("r2");
    sheet.leave("r3");
  }),
  "the caller asks for another cell": () => inPage((sheet) => sheet.setCell({ row: "r6", col: "note" })),
  "the caller asks for a cell that comes later": async () => {
    await inPage((sheet) => sheet.setCell({ row: "late", col: "unit" }));
    await inPage((sheet) => sheet.enter("late", 2));
  },
  "the caller names the same cell again": () => inPage((sheet) => sheet.setCell({ row: "r4", col: "unit" })),
  "the caller gives the grid the keys": () => inPage((sheet) => sheet.takeKeys()),
  "a new row, and the caller asks for it": () => inPage((sheet) => {
    sheet.enter("new", 5);
    sheet.setCell({ row: "new", col: "unit" });
  }),
  "its row is removed, and the caller asks for the next": () => inPage((sheet) => {
    sheet.leave("r4");
    sheet.setCell({ row: "r5", col: "unit" });
  }),
  "the caller asks for no cell": () => inPage((sheet) => sheet.setCell(null)),
  "another window and back": async () => {
    await away();
    await back();
  },
  "its row leaves while in another window": async () => {
    await away();
    await EVENTS["its row leaves"]();
    await back();
  },
  "its row returns while in another window": async () => {
    await away();
    await EVENTS["its row returns"]();
    await back();
  },
  "paste of a sheet that names its people": () => pasted("1\n2"),
  "paste of a value that names nobody": () => pasted("1"),
  "a range whose first row then leaves": async () => {
    await cell("r5.unit").click();
    await cell("r7.unit").click({ modifiers: ["Shift"] });
    await inPage((sheet) => sheet.leave("r5"));
    await expect(mounted.page.locator('[aria-selected="true"]')).toHaveCount(1);
  },
  "a range that someone enters": async () => {
    await cell("r5.unit").click();
    await cell("r7.unit").click({ modifiers: ["Shift"] });
    await expect(mounted.page.locator('[aria-selected="true"]')).toHaveCount(3);
    await inPage((sheet) => sheet.enter("new", 6));
    await expect(mounted.page.locator('[aria-selected="true"]')).toHaveCount(1);
  },
  "an arrow with Shift": () => press("Shift+ArrowDown"),
  "F8": () => press("F8"),
  "its column is taken away": () => inPage((sheet) => sheet.setKeys(["note"])),
  "its column comes back": async () => {
    await EVENTS["its column is taken away"]();
    await inPage((sheet) => sheet.setKeys(["unit", "note"]));
  },
} satisfies Record<string, () => Promise<unknown>>;

/** Where the focus is after it, then what was written once "xy" and Enter are typed; or why it cannot happen. */
type Outcome = readonly [focus: string, ...said: string[]] | string;
const R4 = ["r4.unit", "r4.unit=xy"] as const, OPEN = ["r4.unit", "r4.unit=Abxy"] as const, NOBODY = ["grid", "Choose a cell first"] as const, OUTSIDE = ["outside", "outside=xy"] as const;
const THERE = "it is there already", GONE = "it has left already", TEXT = "a paste into an open cell is the text field's own", NOT_MINE = "the key or the paste is not the grid's";
// Firefox under the test runner takes no letters in any input, a bare one too, once Shift and an arrow were pressed in it.
const SHIFT: Outcome = process.env.E2E_BROWSER === "firefox" ? "the test runner's Firefox loses the letters after it" : OPEN;
const TABLE: Record<keyof typeof EVENTS, readonly [chosen: Outcome, open: Outcome, kept: Outcome, none: Outcome, outside: Outcome]> = {
  "its row leaves": [NOBODY, OPEN, GONE, GONE, OUTSIDE],
  "its row returns": [THERE, THERE, OPEN, R4, THERE],
  "a row above leaves": [R4, OPEN, OPEN, NOBODY, OUTSIDE],
  "a row above enters": [R4, OPEN, OPEN, NOBODY, OUTSIDE],
  "several rows leave within a frame": [R4, OPEN, OPEN, NOBODY, OUTSIDE],
  "the caller asks for another cell": [["r6.note", "r6.note=xy"], ["r6.note", "r4.unit=Ab", "r6.note=xy"], ["r6.note", "r4.unit=Ab", "r6.note=xy"], ["r6.note", "r6.note=xy"], ["r6.note", "r6.note=xy"]],
  "the caller asks for a cell that comes later": [["late.unit", "late.unit=xy"], ["late.unit", "r4.unit=Ab", "late.unit=xy"], ["late.unit", "r4.unit=Ab", "late.unit=xy"], ["late.unit", "late.unit=xy"], OUTSIDE],
  "the caller names the same cell again": [R4, OPEN, OPEN, NOBODY, OUTSIDE],
  "the caller gives the grid the keys": [R4, OPEN, OPEN, NOBODY, R4],
  "a new row, and the caller asks for it": [["new.unit", "new.unit=xy"], ["new.unit", "r4.unit=Ab", "new.unit=xy"], ["new.unit", "r4.unit=Ab", "new.unit=xy"], ["new.unit", "new.unit=xy"], ["new.unit", "new.unit=xy"]],
  "its row is removed, and the caller asks for the next": [["r5.unit", "r5.unit=xy"], ["r5.unit", "r4.unit=Ab", "r5.unit=xy"], GONE, GONE, ["r5.unit", "r5.unit=xy"]],
  "the caller asks for no cell": [NOBODY, ["grid", "r4.unit=Ab", "Choose a cell first"], ["grid", "r4.unit=Ab", "Choose a cell first"], NOBODY, OUTSIDE],
  "another window and back": [R4, OPEN, OPEN, NOBODY, OUTSIDE],
  "its row leaves while in another window": [NOBODY, OPEN, GONE, GONE, OUTSIDE],
  "its row returns while in another window": [THERE, THERE, OPEN, R4, THERE],
  "paste of a sheet that names its people": [["r4.unit", "paste at r4.unit", "r4.unit=xy"], TEXT, TEXT, ["grid", "paste at no cell", "Choose a cell first"], NOT_MINE],
  "paste of a value that names nobody": [["r4.unit", "paste at r4.unit", "r4.unit=xy"], TEXT, TEXT, ["grid", "paste at no cell", "Choose a cell first"], NOT_MINE],
  "a range whose first row then leaves": [["r7.unit", "r7.unit=xy"], ["r7.unit", "r4.unit=Ab", "r7.unit=xy"], ["r7.unit", "r4.unit=Ab", "r7.unit=xy"], ["r7.unit", "r7.unit=xy"], ["r7.unit", "r7.unit=xy"]],
  "a range that someone enters": [["r7.unit", "r7.unit=xy"], ["r7.unit", "r4.unit=Ab", "r7.unit=xy"], ["r7.unit", "r4.unit=Ab", "r7.unit=xy"], ["r7.unit", "r7.unit=xy"], ["r7.unit", "r7.unit=xy"]],
  // From no cell, a key that moves chooses the one now in that place.
  "an arrow with Shift": [["r5.unit", "r5.unit=xy"], SHIFT, SHIFT, ["r5.unit", "r5.unit=xy"], NOT_MINE],
  "F8": [["r8.unit", "r8.unit=xy"], OPEN, OPEN, ["r8.unit", "r8.unit=xy"], NOT_MINE],
  "its column is taken away": [NOBODY, OPEN, OPEN, NOBODY, OUTSIDE],
  "its column comes back": [R4, OPEN, OPEN, NOBODY, OUTSIDE],
};

const focus = () => mounted.page.evaluate(() => {
  const at = document.activeElement!;
  return at.getAttribute("role") === "grid" ? "grid" : (at.getAttribute("aria-label") ?? at.tagName);
});
let n = 0;
for (const [event, outcomes] of Object.entries(TABLE) as [keyof typeof EVENTS, readonly Outcome[]][])
  for (const [i, state] of (Object.keys(STATES) as (keyof typeof STATES)[]).entries()) {
    const outcome = outcomes[i]!;
    if (typeof outcome === "string") test.skip(`${state}: ${event} (${outcome})`);
    else test(`${state}: ${event}`, async () => {
      const { page } = mounted, errors: string[] = [], note = (error: Error) => void errors.push(error.message);
      page.on("pageerror", note);
      await page.evaluate((key) => (window as unknown as Sheet).fresh(key), ++n);
      await expect(page.getByRole("row")).toHaveCount(11);
      await STATES[state]();
      await EVENTS[event]();
      const at = await focus();
      await page.keyboard.type("xy");
      await page.keyboard.press("Enter");
      const said = await page.evaluate(() => {
        const outside = document.querySelector<HTMLInputElement>("#outside")!;
        const says = [...document.querySelectorAll('[role="grid"] > [role="status"]')].map((el) => el.textContent!).filter((text) => text);
        return [...(window as unknown as Sheet).said, ...(outside.value ? [`outside=${outside.value}`] : []), ...says];
      });
      page.off("pageerror", note);
      expect([errors, at, ...said]).toEqual([[], ...outcome]);
    });
  }

test("a paste that needs a cell says so until one is chosen", async () => {
  const { page } = mounted, says = page.getByRole("status").filter({ hasText: "Choose a cell first" });
  await page.evaluate((key) => (window as unknown as Sheet).fresh(key), ++n);
  await STATES["no cell, its row left"]();
  await EVENTS["paste of a sheet that names its people"]();
  await expect(says).toHaveCount(0);
  await EVENTS["paste of a value that names nobody"]();
  await expect(says).toBeVisible();
  await press("ArrowDown");
  await expect(says).toHaveCount(0);
  await expect(cell("r5.unit").locator("input")).toBeFocused();
});

test("with no cell chosen, F8 takes the first error from that place on, the one in it now too, and past the end the first of all", async () => {
  for (const [chosen, at] of [["r7", "r8.unit"], ["r9", "r8.unit"]] as const) {
    await mounted.page.evaluate((key) => (window as unknown as Sheet).fresh(key), ++n);
    await cell(`${chosen}.unit`).click();
    await mounted.page.evaluate((id) => (window as unknown as Sheet).leave(id), chosen);
    await expect.poll(focus).toBe("grid");
    await press("F8");
    await expect.poll(focus).toBe(at);
  }
});

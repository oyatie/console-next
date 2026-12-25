// SPDX-License-Identifier: LicenseRef-Proprietary
// Whose cell takes the next letter, where the focus is, and what becomes of typed text: for every state the grid can be
// in and everything that can happen to it. A pair that cannot happen says why. Undo, redo, Remove row and Add row are the
// caller's: to the grid they are a row that leaves or returns and a cell that is asked for.
import { expect } from "@playwright/test";
import { afterAll, beforeAll, test } from "vitest";
import { e2eBrowser } from "../../../../../e2e/browser";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";
import type { Sheet } from "./sheet-grid.browser-fixture";
import { ASKS, COLUMN, REST, TABLE, below, type Outcomes } from "./sheet-grid-keys.outcomes";

let mounted: MountedGallery;
beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "sheet-grid-keys-test",
    lang: "en",
    readySelector: '[aria-label="People"]',
    viewport: { width: 1280, height: 800 },
    moduleCode: "import '/apps/web/src/ui/sheet-grid/sheet-grid.browser-fixture.tsx';",
  });
  mounted.page.setDefaultTimeout(4_000);
}, 60_000);
afterAll(async () => {
  await mounted?.close();
});

const press = (...keys: string[]) => keys.reduce((done, key) => done.then(() => mounted.page.keyboard.press(key)), Promise.resolve());
const cell = (label: string) => mounted.page.getByRole("gridcell", { name: label, exact: true });
/** Runs in the page, and lets it draw. */
const inPage = async (run: (sheet: Sheet) => unknown) => {
  await mounted.page.evaluate(`(async () => { await window.now(() => (${run.toString()})(window)); await new Promise(requestAnimationFrame); })()`);
};
/** As a browser does when the person goes to another window: a blur, though the element stays the document's active one. */
const away = () => inPage(() => ["blur", "focusout"].forEach((type) => document.activeElement!.dispatchEvent(new FocusEvent(type, { bubbles: type === "focusout" }))));
const back = () => inPage(() => ["focus", "focusin"].forEach((type) => document.activeElement!.dispatchEvent(new FocusEvent(type, { bubbles: type === "focusin" }))));
/** What each paste brings. Copied and pasted from the keyboard: the browser says where a paste goes, and lets the page draw between two of its listeners. */
const COPIED = { "a paste of a sheet that names its people": "1\n2", "a paste of a value": "1", "a paste after which its row leaves": "and leaves" };
const copy = async (text: string) => {
  await mounted.page.evaluate((value) => {
    const from = document.body.appendChild(document.createElement("textarea"));
    from.value = value;
    from.select();
  }, text);
  await press("ControlOrMeta+c");
  await mounted.page.evaluate(() => document.querySelector("body > textarea")!.remove());
};
const paste = () => press("ControlOrMeta+v");
const far = (to = 9_999) => mounted.page.locator("#scroller").evaluate((el, top) => new Promise((drawn) => {
  // Firefox shows the caret a frame after a letter, and would scroll back.
  requestAnimationFrame(() => requestAnimationFrame(() => {
    el.addEventListener("scroll", () => requestAnimationFrame(drawn), { once: true });
    el.scrollTop = top;
  }));
}), to);
const leaves = () => inPage((sheet) => sheet.leave("r4"));
/** As a Korean or a Japanese keyboard does: the syllable is in the cell, and not yet its text. */
const SYLLABLE = "\u3042";
const compose = async (method: "Input.imeSetComposition" | "Input.insertText") => {
  const cdp = await mounted.page.context().newCDPSession(mounted.page);
  await cdp.send(method as "Input.imeSetComposition", { text: SYLLABLE, selectionStart: 1, selectionEnd: 1 });
  await cdp.detach();
};

/** What the grid can be in: which cell takes the letters, and whether the grid has the keys. Each is tried again with the list scrolled away from that cell. */
const STATES = {
  "a cell chosen": () => cell("r4.unit").click(),
  "a cell open": async () => {
    await STATES["a cell chosen"]();
    await mounted.page.keyboard.type("Ab");
  },
  "a syllable being composed": async () => {
    await STATES["a cell chosen"]();
    await compose("Input.imeSetComposition");
  },
  "a cell open whose row left": async () => {
    await STATES["a cell open"]();
    await leaves();
  },
  "no cell, its row left": async () => {
    await STATES["a cell chosen"]();
    await leaves();
  },
  "the keys outside": async () => {
    await STATES["a cell chosen"]();
    await mounted.page.locator("#outside").focus();
  },
  "the keys outside, no cell": async () => {
    await STATES["the keys outside"]();
    await leaves();
  },
} satisfies Record<string, () => Promise<void>>;

/** `at`: how far down the list is scrolled, for whoever presses on the rows there. */
const range = async (at: number) => {
  await cell(`r${at + 5}.unit`).click();
  await cell(`r${at + 7}.unit`).click({ modifiers: ["Shift"] });
  await expect(mounted.page.locator('[aria-selected="true"]')).toHaveCount(3);
};
/** The list, the page or another program: the person asked for nothing, and the view stays where it is. */
const HAPPENS = {
  "its row leaves": leaves,
  "its row and the one above leave": () => inPage((sheet) => sheet.leave("r3", "r4")),
  "the row below leaves": () => inPage((sheet) => sheet.leave("r5")),
  "its row returns": () => inPage((sheet) => sheet.enter("r4", "r5")),
  "a row above leaves": () => inPage((sheet) => sheet.leave("r1")),
  "a row above enters": () => inPage((sheet) => sheet.enter("new", "r1")),
  "several rows leave within a frame": () => inPage(async (sheet) => {
    sheet.leave("r0");
    await new Promise(requestAnimationFrame);
    sheet.now(() => sheet.leave("r1"));
    sheet.now(() => sheet.leave("r2", "r3"));
  }),
  "the list is empty for a moment": async () => {
    await inPage((sheet) => sheet.empty(true));
    await inPage((sheet) => sheet.empty(false));
  },
  "the rows change their order": () => inPage((sheet) => sheet.sort()),
  "the rows grow taller": () => inPage(async () => {
    document.querySelector<HTMLElement>('[role="grid"]')!.style.setProperty("--row-h", "60px");
    await new Promise(requestAnimationFrame);
  }),
  "the view gets lower": () => inPage(async () => {
    document.querySelector<HTMLElement>("#scroller")!.style.height = "200px";
    await new Promise(requestAnimationFrame);
  }),
  "the columns change places": () => inPage((sheet) => sheet.setKeys(["note", "unit"])),
  "its column is taken away": () => inPage((sheet) => sheet.setKeys(["note"])),
  "its column comes back": async () => {
    await HAPPENS["its column is taken away"]();
    await inPage((sheet) => sheet.setKeys(["unit", "note"]));
  },
  "the caller names the same cell again": () => inPage((sheet) => sheet.setCell({ row: "r4", col: "unit" })),
  "the caller asks for a cell that comes later": async () => {
    await inPage((sheet) => sheet.setCell({ row: "late", col: "unit" }));
    await inPage((sheet) => sheet.enter("late", "r2"));
  },
  "the caller asks for no cell": () => inPage((sheet) => sheet.setCell(null)),
  "another window and back": async () => {
    await away();
    await back();
  },
  "its row leaves while in another window": async () => {
    await away();
    await leaves();
    await back();
  },
  "its row returns while in another window": async () => {
    await away();
    await HAPPENS["its row returns"]();
    await back();
  },
  // The bar and the space under a short list are the scroller's own.
  "a press on the scroll bar": () => mounted.page.locator("#scroller").click({ position: { x: 1270, y: 200 } }),
  "a press on another sheet's scroll bar": () => mounted.page.locator("#other").click({ position: { x: 600, y: 90 } }),
  "a press on a heading": () => mounted.page.getByRole("columnheader", { name: "note" }).click(),
} satisfies Record<string, () => Promise<unknown>>;
/** The person or the caller asks for a cell, or works in one: it is in view after that. */
const ASKED = {
  "the caller asks for another cell": () => inPage((sheet) => sheet.setCell({ row: "r6", col: "note" })),
  "the caller gives the grid the keys": () => inPage((sheet) => sheet.takeKeys()),
  "a new row, and the caller asks for it": () => inPage((sheet) => {
    sheet.enter("new", "r5");
    sheet.setCell({ row: "new", col: "unit" });
  }),
  "its row is removed, and the caller asks for the next": () => inPage((sheet) => {
    sheet.leave("r4");
    sheet.setCell({ row: "r5", col: "unit" });
  }),
  "a press on somebody's name": (at) => mounted.page.getByRole("gridcell", { name: `r${at + 6}`, exact: true }).click(),
  "a press on somebody's row number": (at) => mounted.page.getByRole("rowheader", { name: `${at === 20 ? 7 : at + 7}`, exact: true }).click(),
  "a press on somebody's status": (at) => mounted.page.getByRole("row").filter({ has: cell(`r${at + 6}.unit`) }).locator("> :last-child").click(),
  "the right button on somebody's name": (at) => mounted.page.getByRole("gridcell", { name: `r${at + 6}`, exact: true }).click({ button: "right" }),
  "a press on its own cell": () => cell("r4.unit").click(),
  "a press on its own name": () => mounted.page.getByRole("gridcell", { name: "r4", exact: true }).click(),
  "a double press on a cell": (at) => cell(`r${at + 6}.unit`).dblclick(),
  "a range whose first row then leaves": async (at) => {
    await range(at);
    await mounted.page.evaluate((id) => (window as unknown as Sheet).leave(id), `r${at + 5}`);
    await expect(mounted.page.locator('[aria-selected="true"]')).toHaveCount(1);
  },
  "a range that someone enters": async (at) => {
    await range(at);
    await mounted.page.evaluate((id) => (window as unknown as Sheet).enter("new", id), `r${at + 6}`);
    await expect(mounted.page.locator('[aria-selected="true"]')).toHaveCount(1);
  },
  "a press with Ctrl inside a range": async (at) => {
    await range(at);
    await cell(`r${at + 6}.unit`).click({ modifiers: ["Control"] });
  },
} satisfies Record<string, (at: number) => Promise<unknown>>;
/** Keys go to the element that has them, and in a syllable to the keyboard that composes it. */
const KEYS = {
  "a paste of a sheet that names its people": paste,
  "a paste of a value": paste,
  "a paste after which its row leaves": paste,
  "Tab from outside": () => press(e2eBrowser() === "webkit" ? "Alt+Shift+Tab" : "Shift+Tab"),
  "an arrow with Shift": () => press("Shift+ArrowDown"),
  "F8": () => press("F8"),
  "F2": () => press("F2"),
  "Enter": () => press("Enter"),
  "Escape": () => press("Escape"),
  "Space": () => press("Space"),
  "Delete": () => press("Delete"),
} satisfies Record<string, () => Promise<unknown>>;
const EVENTS: Record<string, (at: number) => Promise<unknown>> = { ...HAPPENS, ...ASKED, ...KEYS };

const says = () => mounted.page.getByRole("status").filter({ hasText: ASKS });
/** The element that has the keys, and whether the person sees it. */
const focus = () => mounted.page.evaluate(() => {
  const at = document.activeElement!, box = at.getBoundingClientRect(), view = document.querySelector("#scroller")!.getBoundingClientRect();
  if (at.getAttribute("role") === "grid") return "grid";
  return `${at.getAttribute("aria-label") ?? at.tagName}${at.closest("#scroller") && (box.top < view.top || box.bottom > view.bottom) ? " out of view" : ""}`;
});
let n = 0;
const fresh = () => mounted.page.evaluate((key) => (window as unknown as Sheet).fresh(key), ++n);
/** Where the list is, and on Windows once more what a person presses. */
for (const [at, view, system = "MacIntel"] of [[0, ""], [0, ", on Windows", "Win32"], [20, ", below the view"], [50, ", scrolled away"]] as const)
  for (const [event, outcomes] of Object.entries(TABLE(at, system === "Win32")) as [keyof typeof COPIED, Outcomes][])
    for (const state of Object.keys(STATES) as (keyof typeof STATES)[]) {
      const name = `${state}${view}: ${event}`, composed = state === "a syllable being composed";
      const outcome = at && e2eBrowser() === "webkit" && event.includes(" change ") ? "WebKit brings an input that React moves into view" : composed && (event in KEYS || event.includes("another window")) ? "the syllable is finished first" : composed && e2eBrowser() !== "chromium" ? "the test runner composes in Chromium only" : outcomes[COLUMN[state]]!;
      if (system === "Win32" && !(event in KEYS || /press|button/.test(event))) continue;
      if (typeof outcome === "string") test.skip(`${name} (${outcome})`);
      else test(name, async () => {
        const { page } = mounted, errors: string[] = [], note = (error: Error) => void errors.push(error.message);
        page.on("pageerror", note);
        await page.evaluate((platform) => ["platform", "userAgentData"].forEach((key, i) => Object.defineProperty(navigator, key, { value: i ? undefined : platform, configurable: true })), system);
        await fresh();
        await expect(cell("r0.unit")).toBeVisible();
        if (event in COPIED) await copy(COPIED[event]);
        // In the other order the cell stands far down, and the view goes back to the top.
        if (at === 20) await inPage((sheet) => sheet.sort()).then(() => far());
        await STATES[state]();
        if (at) await far(at === 20 ? 0 : undefined);
        await EVENTS[event]!(at);
        await inPage(() => new Promise(requestAnimationFrame));
        const now = `${await focus()}${(await says().count()) ? ", and it asks" : ""}`;
        if (await page.evaluate(() => (window as unknown as Sheet).composing === document.activeElement)) await compose("Input.insertText");
        await page.keyboard.type("xy");
        const typed = await focus();
        await page.keyboard.press("Enter");
        const leads = await focus();
        const said = await page.evaluate(() => {
          const outside = document.querySelector<HTMLInputElement>("#outside")!;
          const tips = Array.from(document.querySelectorAll('[role="grid"] > [role="status"]'), (el) => el.textContent!);
          return [...(window as unknown as Sheet).said, ...(outside.value ? [`outside=${outside.value}`] : []), ...tips];
        });
        page.off("pageerror", note);
        const [where, ...wrote] = outcome.map((text) => (composed ? text.replace("Ab", SYLLABLE) : text));
        // What only happens leaves the view alone, and what the person does in a cell brings it into view. A key that does nothing brings it there in some browsers, and an empty list has nowhere to be scrolled to.
        const empty = event.includes("empty"), anywhere = empty || (event in KEYS && outcome === REST[COLUMN[state]]);
        const stays = at && event in HAPPENS && !empty && where!.includes(".") ? " out of view" : "";
        const then = where!.replace(", and it asks", "");
        expect([errors, anywhere ? now.replace(" out of view", "") : now, typed, leads, ...said]).toEqual([[], where + stays, then, below(then, event), ...wrote]);
      });
    }

test("a press on any cell of somebody's row, with either button, takes the letters and a paste to that person", async () => {
  const { page } = mounted, row = page.getByRole("row").filter({ has: cell("r9.unit") });
  await fresh();
  await copy("1");
  const cells = await row.locator("> *").count();
  expect(cells).toBe(Number(await page.getByRole("grid", { name: "People" }).getAttribute("aria-colcount")));
  for (const button of ["left", "right"] as const) for (let i = 0; i < cells; i++) {
    await fresh();
    await cell("r3.note").click();
    // A cell that takes values has its own name; any other stands for the column chosen before.
    const own = await row.locator("> *").nth(i).getAttribute("aria-label");
    await row.locator("> *").nth(i).click({ button });
    await page.keyboard.type("Chef");
    await press("Enter");
    expect([button, i, ...(await page.evaluate(() => (window as unknown as Sheet).said))]).toEqual([button, i, `${own ?? "r9.note"}=Chef`]);
    await cell("r3.note").click();
    await row.locator("> *").nth(i).click({ button });
    await paste();
    expect(await page.evaluate(() => (window as unknown as Sheet).said.at(-1))).toBe(`paste at ${own ?? "r9.note"}`);
  }
});

test("the right button inside a chosen range keeps the range, and outside it chooses the cell", async () => {
  await fresh();
  await cell("r2.unit").click();
  await cell("r5.unit").click({ modifiers: ["Shift"] });
  await cell("r3.unit").click({ button: "right" });
  const chosen = mounted.page.locator('[aria-selected="true"]');
  await expect(chosen).toHaveCount(4);
  await press("Delete");
  expect(await mounted.page.evaluate(() => (window as unknown as Sheet).said)).toEqual(["r2.unit=", "r3.unit=", "r4.unit=", "r5.unit="]);
  await cell("r7.unit").click({ button: "right" });
  await expect(chosen).toHaveCount(1);
  expect(await focus()).toBe("r7.unit");
});

test("two presses in an open cell are its text's, and take nothing back", async () => {
  await fresh();
  await STATES["a cell open"]();
  await cell("r4.unit").dblclick();
  await press("ArrowRight");
  await mounted.page.keyboard.type("xy");
  await press("Enter");
  expect(await mounted.page.evaluate(() => (window as unknown as Sheet).said)).toEqual(["r4.unit=Abxy"]);
});

test("the grid asks for a cell until one is chosen", async () => {
  await fresh();
  await STATES["no cell, its row left"]();
  await press("x");
  await expect(says()).toBeVisible();
  await press("ArrowDown");
  await expect(says()).toHaveCount(0);
  await expect(cell("r5.unit").locator("input")).toBeFocused();
});

test("with no cell chosen, F8 takes the first error from that place on, the one in it now too, and past the end the first of all", async () => {
  for (const [chosen, at] of [["r7", "r8.unit"], ["r59", "r8.unit"]] as const) {
    await fresh();
    if (chosen === "r59") await far();
    await cell(`${chosen}.unit`).click();
    await mounted.page.evaluate((id) => (window as unknown as Sheet).leave(id), chosen);
    await expect.poll(focus).toBe("grid");
    await press("F8");
    await expect.poll(focus).toBe(at);
  }
});

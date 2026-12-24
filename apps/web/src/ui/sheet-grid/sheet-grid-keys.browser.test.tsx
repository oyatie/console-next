// SPDX-License-Identifier: LicenseRef-Proprietary
// Whose cell takes the next letter, where the focus is, and what becomes of typed text: for every state the grid can be
// in and everything that can happen to it. A pair that cannot happen says why. Undo, redo, Remove row and Add row are the
// caller's: to the grid they are a row that leaves or returns and a cell that is asked for.
import { expect } from "@playwright/test";
import { afterAll, beforeAll, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";
import type { Sheet } from "./sheet-grid.browser-fixture";

let mounted: MountedGallery;
beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "sheet-grid-keys-test",
    lang: "en",
    readySelector: '[role="grid"]',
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
  await mounted.page.evaluate(`(async () => { await (${run.toString()})(window); await new Promise(requestAnimationFrame); })()`);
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
const far = () => mounted.page.locator("#scroller").evaluate((el) => new Promise((drawn) => {
  // Firefox shows the caret a frame after a letter, and would scroll back.
  requestAnimationFrame(() => requestAnimationFrame(() => {
    el.addEventListener("scroll", () => requestAnimationFrame(drawn), { once: true });
    el.scrollTop = 9_999;
  }));
}));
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
    await inPage((sheet) => sheet.enter("late", 2));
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
  "a press on a heading": () => mounted.page.getByRole("columnheader", { name: "note" }).click(),
} satisfies Record<string, () => Promise<unknown>>;
/** The person or the caller asks for a cell, or works in one: it is in view after that. */
const ASKED = {
  "the caller asks for another cell": () => inPage((sheet) => sheet.setCell({ row: "r6", col: "note" })),
  "the caller gives the grid the keys": () => inPage((sheet) => sheet.takeKeys()),
  "a new row, and the caller asks for it": () => inPage((sheet) => {
    sheet.enter("new", 5);
    sheet.setCell({ row: "new", col: "unit" });
  }),
  "its row is removed, and the caller asks for the next": () => inPage((sheet) => {
    sheet.leave("r4");
    sheet.setCell({ row: "r5", col: "unit" });
  }),
  "a press on somebody's name": (at) => mounted.page.getByRole("gridcell", { name: `r${at + 6}`, exact: true }).click(),
  "a press on somebody's row number": (at) => mounted.page.getByRole("rowheader", { name: `${at + 7}`, exact: true }).click(),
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
    await mounted.page.evaluate((r) => (window as unknown as Sheet).enter("new", r), at + 6);
    await expect(mounted.page.locator('[aria-selected="true"]')).toHaveCount(1);
  },
} satisfies Record<string, (at: number) => Promise<unknown>>;
/** Keys go to the element that has them, and in a syllable to the keyboard that composes it. */
const KEYS = {
  "a paste of a sheet that names its people": paste,
  "a paste of a value": paste,
  "a paste after which its row leaves": paste,
  "Tab from outside": () => press(process.env.E2E_BROWSER === "webkit" ? "Alt+Shift+Tab" : "Shift+Tab"),
  "an arrow with Shift": () => press("Shift+ArrowDown"),
  "F8": () => press("F8"),
  "F2": () => press("F2"),
  "Enter": () => press("Enter"),
  "Escape": () => press("Escape"),
  "Space": () => press("Space"),
  "Delete": () => press("Delete"),
} satisfies Record<string, () => Promise<unknown>>;
const EVENTS: Record<string, (at: number) => Promise<unknown>> = { ...HAPPENS, ...ASKED, ...KEYS };

/** Where the focus is after it and whether the grid asks for a cell, then what was written once "xy" and Enter are typed; or why it cannot happen. */
type Outcome = readonly [focus: string, ...said: string[]] | string;
type Outcomes = readonly [chosen: Outcome, open: Outcome, kept: Outcome, none: Outcome, outside: Outcome, neither: Outcome];
const ASKS = "Choose a cell first";
const R4 = ["r4.unit", "r4.unit=xy"] as const, OPEN = ["r4.unit", "r4.unit=Abxy"] as const, NOBODY = ["grid", ASKS] as const, OUTSIDE = ["outside", "outside=xy"] as const;
/** What comes of a state in which nothing happens. */
const REST: readonly Outcome[] = [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE];
const next = (label: string, ...before: string[]) => [label, ...before, `${label}=xy`] as const, SAVED = "r4.unit=Ab";
const THERE = "it is there already", GONE = "it has left already", LINES = "each browser joins the lines in its own way", NOT_MINE = "the key is not the grid's", INSIDE = "the keys are inside";
// Firefox under the test runner takes no letters in any input, a bare one too, once Shift and an arrow were pressed in it.
const SHIFT: Outcome = process.env.E2E_BROWSER === "firefox" ? "the test runner's Firefox loses the letters after it" : OPEN;
/** The syllable is what was typed so far, in a cell that is open. */
const COLUMN: Record<keyof typeof STATES, number> = {
  "a cell chosen": 0, "a cell open": 1, "a syllable being composed": 1, "a cell open whose row left": 2, "no cell, its row left": 3, "the keys outside": 4, "the keys outside, no cell": 5,
};
const was = (label: string, ...before: string[]) => [label, ...before, `${label}=Wasxy`] as const;
/** `gone`: the cell where the row that left counts no more. */
const every = (label: string, gone = label): Outcomes => [next(label), next(label, SAVED), next(label, SAVED), next(gone), next(label), next(gone)];
const never = (why: string): Outcomes => [why, why, why, why, why, why];
const TABLE = (at: number): Record<keyof typeof HAPPENS | keyof typeof ASKED | keyof typeof KEYS, Outcomes> => ({
  "its row leaves": [NOBODY, OPEN, GONE, GONE, OUTSIDE, GONE],
  "its row returns": [THERE, THERE, OPEN, R4, THERE, OUTSIDE],
  "a row above leaves": [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "a row above enters": [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "several rows leave within a frame": [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "the rows change their order": [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "the rows grow taller": [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "the view gets lower": [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "the columns change places": [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "its column is taken away": [NOBODY, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "its column comes back": [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "the caller names the same cell again": [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "the caller asks for a cell that comes later": [next("late.unit"), next("late.unit", SAVED), next("late.unit", SAVED), next("late.unit"), OUTSIDE, OUTSIDE],
  "the caller asks for no cell": [NOBODY, ["grid", SAVED, ASKS], ["grid", SAVED, ASKS], NOBODY, OUTSIDE, OUTSIDE],
  "another window and back": [R4, OPEN, OPEN, NOBODY, OUTSIDE, OUTSIDE],
  "its row leaves while in another window": [NOBODY, OPEN, GONE, GONE, OUTSIDE, GONE],
  "its row returns while in another window": [THERE, THERE, OPEN, R4, THERE, OUTSIDE],
  "a press on a heading": [R4, next("r4.unit", SAVED), ["grid", SAVED, ASKS], NOBODY, R4, NOBODY],
  "the caller asks for another cell": every("r6.note"),
  "the caller gives the grid the keys": [R4, OPEN, OPEN, NOBODY, R4, NOBODY],
  "a new row, and the caller asks for it": every("new.unit"),
  "its row is removed, and the caller asks for the next": [next("r5.unit"), next("r5.unit", SAVED), GONE, GONE, next("r5.unit"), GONE],
  "a press on somebody's name": every(`r${at + 6}.unit`),
  // The number counts a row that left as long as its cell is open.
  "a press on somebody's row number": every(`r${at + 6}.unit`, `r${at + 7}.unit`),
  "a press on its own cell": at ? never("it is out of view") : [R4, OPEN, OPEN, GONE, R4, GONE],
  "a press on its own name": at ? never("it is out of view") : [R4, next("r4.unit", SAVED), ["grid", SAVED, ASKS], GONE, R4, GONE],
  "a double press on a cell": [was(`r${at + 6}.unit`), was(`r${at + 6}.unit`, SAVED), was(`r${at + 6}.unit`, SAVED), was(`r${at + 6}.unit`), was(`r${at + 6}.unit`), was(`r${at + 6}.unit`)],
  "a range whose first row then leaves": every(`r${at + 7}.unit`),
  "a range that someone enters": every(`r${at + 7}.unit`),
  "a paste of a sheet that names its people": [next("r4.unit", "paste at r4.unit"), LINES, LINES, ["grid", "paste at no cell", ASKS], LINES, LINES],
  "a paste of a value": [next("r4.unit", "paste at r4.unit"), ["r4.unit", "r4.unit=Ab1xy"], ["r4.unit", "r4.unit=Ab1xy"], ["grid, and it asks", "paste at no cell", ASKS], ["outside", "outside=1xy"], ["outside", "outside=1xy"]],
  "a paste after which its row leaves": [["grid", "paste at r4.unit", ASKS], "a paste into an open cell is its text", GONE, GONE, NOT_MINE, GONE],
  // From no cell, a key that moves chooses the one now in that place.
  "Tab from outside": [INSIDE, INSIDE, INSIDE, INSIDE, R4, next("r5.unit")],
  "an arrow with Shift": [next("r5.unit"), SHIFT, SHIFT, next("r5.unit"), NOT_MINE, NOT_MINE],
  "F8": [next("r8.unit"), OPEN, OPEN, next("r8.unit"), NOT_MINE, NOT_MINE],
  "F2": [was("r4.unit"), OPEN, OPEN, NOBODY, NOT_MINE, NOT_MINE],
  "Enter": [was("r4.unit"), next("r5.unit", SAVED), next("r5.unit", SAVED), NOBODY, NOT_MINE, NOT_MINE],
  "Escape": [R4, R4, NOBODY, NOBODY, NOT_MINE, NOT_MINE],
  "Space": [["r4.unit", "r4.unit= xy"], ["r4.unit", "r4.unit=Ab xy"], ["r4.unit", "r4.unit=Ab xy"], ["grid, and it asks", ASKS], NOT_MINE, NOT_MINE],
  "Delete": [["r4.unit", "r4.unit=", "r4.unit=xy"], OPEN, OPEN, NOBODY, NOT_MINE, NOT_MINE],
});

const says = () => mounted.page.getByRole("status").filter({ hasText: ASKS });
/** The element that has the keys, and whether the person sees it. */
const focus = () => mounted.page.evaluate(() => {
  const at = document.activeElement!, box = at.getBoundingClientRect(), view = document.querySelector("#scroller")!.getBoundingClientRect();
  if (at.getAttribute("role") === "grid") return "grid";
  return `${at.getAttribute("aria-label") ?? at.tagName}${at.closest("#scroller") && (box.top < view.top || box.bottom > view.bottom) ? " out of view" : ""}`;
});
let n = 0;
const fresh = () => mounted.page.evaluate((key) => (window as unknown as Sheet).fresh(key), ++n);
for (const at of [0, 50])
  for (const [event, outcomes] of Object.entries(TABLE(at)) as [keyof typeof COPIED, Outcomes][])
    for (const state of Object.keys(STATES) as (keyof typeof STATES)[]) {
      const name = `${state}${at ? ", scrolled away" : ""}: ${event}`, composed = state === "a syllable being composed";
      const outcome = at && process.env.E2E_BROWSER === "webkit" && event.includes(" change ") ? "WebKit brings an input that React moves into view" : composed && (event in KEYS || event.includes("another window")) ? "the syllable is finished first" : composed && process.env.E2E_BROWSER ? "the test runner composes in Chromium only" : outcomes[COLUMN[state]]!;
      if (typeof outcome === "string") test.skip(`${name} (${outcome})`);
      else test(name, async () => {
        const { page } = mounted, errors: string[] = [], note = (error: Error) => void errors.push(error.message);
        page.on("pageerror", note);
        await fresh();
        await expect(cell("r0.unit")).toBeVisible();
        if (event in COPIED) await copy(COPIED[event]);
        await STATES[state]();
        if (at) await far();
        await EVENTS[event]!(at);
        await inPage(() => new Promise(requestAnimationFrame));
        const now = `${await focus()}${(await says().count()) ? ", and it asks" : ""}`;
        if (await page.evaluate(() => (window as unknown as Sheet).composing === document.activeElement)) await compose("Input.insertText");
        await page.keyboard.type("xy");
        const typed = await focus();
        await page.keyboard.press("Enter");
        const said = await page.evaluate(() => {
          const outside = document.querySelector<HTMLInputElement>("#outside")!;
          const tips = Array.from(document.querySelectorAll('[role="grid"] > [role="status"]'), (el) => el.textContent!);
          return [...(window as unknown as Sheet).said, ...(outside.value ? [`outside=${outside.value}`] : []), ...tips];
        });
        page.off("pageerror", note);
        const [where, ...wrote] = outcome.map((text) => (composed ? text.replace("Ab", SYLLABLE) : text));
        // What only happens leaves the view alone, and what the person does in a cell brings it into view. A key that does nothing brings it there in some browsers.
        const stays = at && event in HAPPENS && where!.includes(".") ? " out of view" : "", idle = event in KEYS && outcome === REST[COLUMN[state]];
        expect([errors, idle ? now.replace(" out of view", "") : now, typed, ...said]).toEqual([[], where + stays, where!.replace(", and it asks", ""), ...wrote]);
      });
    }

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

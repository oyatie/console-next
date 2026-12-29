// SPDX-License-Identifier: LicenseRef-Proprietary
// The page the grid's keys test drives: the sheet of sixty rows, and what the test does to it and reads from it.
import { afterAll, beforeAll } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";
import type { Sheet } from "./sheet-grid.browser-fixture";

export let mounted: MountedGallery;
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

export const press = (...keys: string[]) => keys.reduce((done, key) => done.then(() => mounted.page.keyboard.press(key)), Promise.resolve());
export const cell = (label: string) => mounted.page.getByRole("gridcell", { name: label, exact: true });
/** Runs in the page, and lets it draw. */
export const inPage = async (run: (sheet: Sheet) => unknown) => {
  await mounted.page.evaluate(`(async () => { await window.now(() => (${run.toString()})(window)); await new Promise(requestAnimationFrame); })()`);
};
export const copy = async (text: string) => {
  await mounted.page.evaluate((value) => {
    const from = document.body.appendChild(document.createElement("textarea"));
    from.value = value;
    from.select();
  }, text);
  await press("ControlOrMeta+c");
  await mounted.page.evaluate(() => document.querySelector("body > textarea")!.remove());
};
export const paste = () => press("ControlOrMeta+v");
export const far = (to = 9_999) => mounted.page.locator("#scroller").evaluate((el, top) => new Promise((drawn) => {
  // Firefox shows the caret a frame after a letter, and would scroll back.
  requestAnimationFrame(() => requestAnimationFrame(() => {
    el.addEventListener("scroll", () => requestAnimationFrame(drawn), { once: true });
    el.scrollTop = top;
  }));
}), to);
/** Until the list has stood still for a while: some browsers scroll in a movement, and one that scrolls back does it frames later. */
export const settled = () => inPage(async () => {
  const list = document.querySelector("#scroller")!;
  for (let top = -1, still = 0; still < 6; await new Promise(requestAnimationFrame)) {
    still = list.scrollTop === top ? still + 1 : 0;
    top = list.scrollTop;
  }
});
/** As a Korean or a Japanese keyboard does: the syllable is in the cell, and not yet its text. */
export const SYLLABLE = "\u3042";
export const compose = async (method: "Input.imeSetComposition" | "Input.insertText") => {
  const cdp = await mounted.page.context().newCDPSession(mounted.page);
  await cdp.send(method as "Input.imeSetComposition", { text: SYLLABLE, selectionStart: 1, selectionEnd: 1 });
  await cdp.detach();
};

/** The element that has the keys, and whether the person sees it. */
export const focus = () => mounted.page.evaluate(() => {
  const at = document.activeElement!, box = at.getBoundingClientRect(), view = document.querySelector("#scroller")!.getBoundingClientRect();
  if (at.getAttribute("role") === "grid") return "grid";
  return `${at.getAttribute("aria-label") ?? at.tagName}${at.closest("#scroller") && (box.top < view.top || box.bottom > view.bottom) ? " out of view" : ""}`;
});
let n = 0;
export const fresh = (rows = 60) => mounted.page.evaluate(([key, count]) => (window as unknown as Sheet).fresh(key!, count), [++n, rows]);

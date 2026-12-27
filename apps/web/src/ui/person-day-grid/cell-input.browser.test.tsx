// SPDX-License-Identifier: LicenseRef-Proprietary
// Typing on a chosen square of the month view, as an input method and a keyboard send it.
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { expect as element, type CDPSession, type Page } from "@playwright/test";
import entryWords from "../../../../../backend/crates/attendance/domain/data/entry-words.json" with { type: "json" };
import { startFixtureServer } from "../../lib/browser-test";

const [monthFixture] = Object.values(import.meta.glob<string>("../../features/attendance/ui/month-grid-view.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
const TRIP = entryWords.words.business_trip[0]!;
/** The letters as a keyboard shows them on their own. */
const LETTERS = Array.from({ length: 30 }, (_, i) => String.fromCodePoint(0x3131 + i));
/** A syllable as the keys build it up: its first letter, then with its vowel, then whole. */
const steps = (syllable: string) => {
  const [lead, vowel, tail] = [...syllable.normalize("NFD")];
  return [LETTERS.find(letter => letter.normalize("NFKC") === lead)!, (lead! + vowel!).normalize("NFC"), ...(tail ? [syllable] : [])];
};
let harness: Awaited<ReturnType<typeof startFixtureServer>>;
let page: Page, ime: CDPSession;
beforeAll(async () => {
  harness = await startFixtureServer("cell-input");
  page = harness.page;
  ime = await page.context().newCDPSession(page);
}, 60_000);
afterAll(async () => { await harness?.close(); });

const open = async (on: Page) => {
  await on.route("**/month-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="ko"><title>Month grid</title>
    <style>main { display: flex; flex-direction: column; height: 400px; }</style><div id="root"></div><script type="module" src="${monthFixture}"></script></html>` }));
  await on.goto(`${harness.url}month-test`);
  await element(on.getByRole("grid").first()).toBeVisible();
};
beforeEach(() => open(page));

const drafts = () => page.locator("#drafts");
const editor = () => page.locator("[data-editing] input");
const square = (on: Page, person: number, day: number) => on.getByRole("gridcell", { name: new RegExp(`^Person ${person} 2026-10-${String(day).padStart(2, "0")}`) });
const active = () => page.getByRole("grid").first().evaluate(table => document.getElementById(table.getAttribute("aria-activedescendant")!)?.getAttribute("aria-label")?.trim());
const compose = (text: string) => ime.send("Input.imeSetComposition", { text, selectionStart: text.length, selectionEnd: text.length });
const insert = (text: string) => ime.send("Input.insertText", { text });

test("a word composed on a chosen square is kept from its first letter, and the square opens on it", async () => {
  await square(page, 1, 5).click();
  for (const step of steps(TRIP[0]!)) {
    await compose(step);
    await element(editor()).toHaveValue(step);
  }
  await insert(TRIP[0]!);
  for (const step of steps(TRIP[1]!)) await compose(step);
  await insert(TRIP[1]!);
  await element(editor()).toHaveValue(TRIP);
  await page.keyboard.press("Enter");
  await element(drafts()).toHaveText(`{"0001|2026-10-05":"${TRIP}"}`);
  // The next square has the keys, without a press.
  await compose(steps(TRIP[0]!)[0]!);
  await element(editor()).toHaveValue(steps(TRIP[0]!)[0]!);
  expect(await active()).toMatch(/^Person 2 2026-10-05/);
});

test("what is composed replaces the draft of the square, and Escape brings it back", async () => {
  await square(page, 1, 5).click();
  await page.keyboard.type("9-18");
  await page.keyboard.press("Enter");
  await page.keyboard.press("ArrowUp");
  await compose(TRIP[0]!);
  await insert(TRIP[0]!);
  await element(editor()).toHaveValue(TRIP[0]!);
  await page.keyboard.press("Escape");
  await element(editor()).toHaveCount(0);
  await element(drafts()).toHaveText('{"0001|2026-10-05":"9-18"}');
});

// Some browsers send the Enter that ends a composition once, marked as composing; others send it again, plain, before it is let go.
test.each([1, 2])("an Enter that ends the last syllable commits it and moves down one person, sent %i times", async times => {
  await square(page, 1, 5).click();
  await compose(TRIP[0]!);
  await insert(TRIP[0]!);
  await compose(TRIP[1]!);
  const enter = { key: "Enter", code: "Enter", windowsVirtualKeyCode: 13 };
  await ime.send("Input.dispatchKeyEvent", { type: "rawKeyDown", ...enter });
  await insert(TRIP[1]!);
  if (times === 2) await ime.send("Input.dispatchKeyEvent", { type: "rawKeyDown", ...enter });
  await ime.send("Input.dispatchKeyEvent", { type: "keyUp", ...enter });
  await element(drafts()).toHaveText(`{"0001|2026-10-05":"${TRIP}"}`);
  await element(editor()).toHaveCount(0);
  expect(await active()).toMatch(/^Person 2 2026-10-05/);
  // The next Enter is a new press: it opens the square it is on.
  await page.keyboard.press("Enter");
  await element(editor()).toBeFocused();
});

test("a square a finger chooses brings up no keyboard until it is opened", async () => {
  const phone = await page.context().browser()!.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
  const touch = await phone.newPage();
  await open(touch);
  const grid = touch.getByRole("grid").first();
  await square(touch, 1, 2).tap();
  await element(square(touch, 1, 2)).toHaveAttribute("data-focus", "true");
  await element(grid.locator("input")).toHaveCount(0);
  await element(grid).toBeFocused();
  // Keys of a keyboard joined to the phone still work from there.
  await touch.keyboard.type("9-18");
  await touch.keyboard.press("Enter");
  await element(touch.locator("#drafts")).toHaveText('{"0001|2026-10-02":"9-18"}');
  await element(grid).toBeFocused();
  await phone.close();
});

test("Tab reaches the chosen square in one step, and Shift+Tab leads out past the names above it", async () => {
  await square(page, 3, 5).click();
  await page.evaluate(() => { const before = document.createElement("button"); before.id = "before"; document.body.prepend(before); before.focus(); });
  await page.keyboard.press("Tab");
  await element(page.locator("[data-focus] input")).toBeFocused();
  expect(await active()).toMatch(/^Person 3 2026-10-05/);
  for (const name of ["Person 3", "Person 2", "Person 1"]) {
    await page.keyboard.press("Shift+Tab");
    await element(page.getByRole("link", { name, exact: true })).toBeFocused();
  }
  await page.keyboard.press("Shift+Tab");
  await element(page.locator("#before")).toBeFocused();
});

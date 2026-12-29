// SPDX-License-Identifier: LicenseRef-Proprietary
// The wheel, a finger and the Home key over a box in the page turn the page where the box itself has nowhere to go,
// and a pop-up taller than the window turns inside its own edge.
import { afterAll, beforeAll, expect, test } from "vitest";
import type { Locator, Page } from "@playwright/test";
import { browserEngine, chromium, openBrowserTestPage, startHarness } from "../lib/browser-test";

let harness: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  harness = await startHarness("scroll-through", `
    import { createElement as h } from 'react';
    import { createRoot } from 'react-dom/client';
    import { loadCatalog } from '@console/i18n';
    import { Dialog } from '/apps/web/src/ui/dialog.tsx';
    import { DateInput } from '/apps/web/src/ui/date/date-input.tsx';
    import { MenuButton } from '/apps/web/src/ui/menu/menu-button.tsx';
    import { PopoverButton } from '/apps/web/src/ui/popover/popover-button.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('ko');
    const line = i => h('p', { key: i }, 'Line ' + i);
    const lines = Array.from({ length: 30 }, (_, i) => line(i + 1));
    const popups = {
      calendar: () => h(DateInput, { value: '2026-11-15', onChange() {}, label: 'Day', today: '2026-11-15' }),
      popover: () => h(PopoverButton, { label: 'Open', trigger: 'Open', title: 'Lines' }, () => lines),
      menu: () => h(MenuButton, { label: 'Open', onAction() {}, items: lines.map((_, i) => ({ id: String(i), label: 'Line ' + (i + 1), text: 'Line ' + (i + 1) })) }),
    };
    popups.dialog = () => h(Dialog, { open: true, title: 'Lines', onClose() {} }, h('div', { 'data-box': '', style: { overflow: 'auto', flex: 'none' } }, line(0)), lines);
    const name = location.search.slice(1);
    const Shown = popups[name] ?? (await import('/apps/web/src/ui/' + name)).default;
    createRoot(document.getElementById('root')).render(h('main', { 'data-ready': '' }, h(Shown), popups[name] ? null : lines));
  `);
}, 60_000);
afterAll(async () => { await harness?.close(); });

async function show(name: string, width: number, height: number) {
  const { page } = harness;
  await page.setViewportSize({ width, height });
  // The dialog stands beside the page, whose own part is then empty and never counts as visible.
  await openBrowserTestPage(page, `${harness.url}?${name}`, page.locator(name === "dialog" ? ".dialog" : "[data-ready]"));
  return page;
}

/** Turns `box` and what is in it to their end and the page to `box`, then returns a point of it that is in view. */
async function pointIn(box: Locator) {
  await box.evaluate(el => {
    for (const part of [el, ...el.querySelectorAll("*")]) part.scrollTop = part.scrollHeight;
    el.scrollIntoView({ block: "center" });
  });
  return box.evaluate(el => {
    const r = el.getBoundingClientRect();
    return { x: (Math.max(r.left, 0) + Math.min(r.right, innerWidth)) / 2, y: (Math.max(r.top, 0) + Math.min(r.bottom, innerHeight)) / 2 };
  });
}

/** Draws a finger up from `at`: DevTools' own scroll gesture moves nothing in a Chromium on Linux. */
async function finger(page: Page, at: { x: number; y: number }, up: number) {
  const devtools = await page.context().newCDPSession(page);
  const touch = (type: "touchStart" | "touchMove" | "touchEnd", y?: number) =>
    devtools.send("Input.dispatchTouchEvent", { type, touchPoints: y === undefined ? [] : [{ x: at.x, y }] });
  await touch("touchStart", at.y);
  for (let step = 1; step <= 8; step++) await touch("touchMove", at.y - (up * step) / 8);
  await touch("touchEnd");
  await devtools.detach();
}

// In a narrow window these stand in the page's one column; in a wide one the page turns behind a part that fits beside it.
const boxes: [string, string, number, number][] = [
  ["pane-grid/pane-grid.gallery.tsx", "[class*=paneBody]", 390, 420],
  ["pane-grid/pane-grid.gallery.tsx", "[class*=paneFooter]", 390, 420],
  ["flexible-columns/flexible-columns.gallery.tsx", "[data-flexible-columns] aside:visible > [tabindex='0']", 390, 420],
  ["patterns/month-grid.fixture.tsx", "[class*=gridWrap]", 390, 420],
  ["person-day-grid/person-day-grid.gallery.tsx", "[role=grid]", 390, 420],
  ["patterns/record.fixture.tsx", "[class*=spineCol]", 1024, 420],
  ["patterns/wizard.fixture.tsx", "[class*=asideCol]", 1024, 420],
  ["patterns/document-decision.fixture.tsx", "[class*=decisionAside]", 1024, 420],
  ["patterns/record.fixture.tsx", "[class*=spineCol]", 1440, 900],
  ["patterns/wizard.fixture.tsx", "[class*=asideCol]", 1440, 900],
  ["patterns/document-decision.fixture.tsx", "[class*=decisionAside]", 1440, 900],
  ["patterns/register-totals.fixture.tsx", "[class*=registerWrap] tbody", 1440, 420],
];

test.each(boxes)("the wheel over a box that cannot turn further turns the page: %s %s at %ipx", async (name, box, width, height) => {
  const page = await show(name, width, height);
  const at = await pointIn(page.locator(box).first());
  await page.mouse.move(at.x, at.y);
  const top = () => page.evaluate(() => scrollY);
  const before = await top();
  await page.mouse.wheel(0, 120);
  await expect.poll(top).toBeGreaterThan(before);
});

test.skipIf(browserEngine() !== chromium).each(boxes)("a finger over a box that cannot turn further turns the page: %s %s at %ipx", async (name, box, width, height) => {
  const page = await show(name, width, height);
  const at = await pointIn(page.locator(box).first());
  const top = () => page.evaluate(() => scrollY);
  const before = await top();
  await finger(page, at, 120);
  await expect.poll(top).toBeGreaterThan(before);
});

test("the wheel, and a finger, over a box in a dialog that cannot turn turns the dialog", async () => {
  const page = await show("dialog", 390, 420);
  const box = (await page.locator("[data-box]").boundingBox())!, at = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  const top = () => page.locator(".dialog").evaluate(el => el.scrollTop);
  await page.mouse.move(at.x, at.y);
  await page.mouse.wheel(0, 30);
  await expect.poll(top).toBeGreaterThan(0);
  if (browserEngine() !== chromium) return;
  await page.locator(".dialog").evaluate(el => { el.scrollTop = 0; });
  await finger(page, at, 60);
  await expect.poll(top).toBeGreaterThan(0);
});

test("Home and End reach both ends of the page from a row of the pay table", async () => {
  const page = await show("patterns/register-totals.fixture.tsx", 1440, 420);
  const row = page.locator("tbody tr[data-id]").nth(4);
  await row.click();
  const top = () => page.evaluate(() => Math.round(scrollY));
  await page.keyboard.press("End");
  const end = await page.evaluate(() => Math.round(document.documentElement.scrollHeight - innerHeight));
  await expect.poll(top).toBe(end);
  // Chromium drops the key that comes in the very frame another key's move ends.
  await expect.poll(async () => { await page.keyboard.press("Home"); await page.waitForTimeout(400); return top(); }, { timeout: 5_000 }).toBe(0);
});

test.each([["calendar", "30"], ["popover", "Line 30"], ["menu", "Line 30"]])("a %s taller than the window turns inside its own edge", async (name, last) => {
  const page = await show(name, 720, 300);
  await page.getByRole("button").last().click();
  const popup = page.locator("[data-trigger][data-placement]");
  await popup.getByText(last, { exact: true }).last().scrollIntoViewIfNeeded();
  await expect.poll(() => popup.evaluate((el, text) => {
    const edge = el.getBoundingClientRect();
    const found = [...el.querySelectorAll("*")].filter(node => node.childElementCount === 0 && node.textContent === text).pop()!.getBoundingClientRect();
    return edge.bottom <= innerHeight && found.top >= edge.top && found.bottom <= edge.bottom;
  }, last)).toBe(true);
});

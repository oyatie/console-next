// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test as base, type Locator, type Page } from "@playwright/test";
import { e2eBrowser } from "../../../../../../e2e/browser";

export { expect };

export const test = base.extend({
  page: async ({ page }, use) => {
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.addInitScript(() => localStorage.setItem("console.locale", "en"));
    await use(page);
    expect(errors).toEqual([]);
  },
});

/** Safari passes over buttons on Tab alone, on every page. */
export const TAB = e2eBrowser() === "webkit" ? "Alt+Tab" : "Tab";

export async function mount(page: Page, bounded = false, variant = "table", readOnly = false) {
  if (variant === "page") await page.route("**/api/v1/access/me", (route) => route.fulfill({ json: {
    is_ops: false,
    entries: [{ grant_id: "grid-fixture", role_name_ko: "\uc778\uc0ac \ub2f4\ub2f9", domain: "hr_basic", level: "edit", enforcement: "ENFORCED", scope: { kind: "TENANT" } }],
  } }));
  // Mount just this entry through the real dev route; unrelated galleries can open body portals.
  await page.route("**/src/gallery/gallery.tsx", (route) => route.fulfill({
    contentType: "text/javascript",
    body: 'export { default as Gallery } from "/src/features/people/ui/grid-table.gallery.tsx";',
  }));
  await page.goto(`/_gallery?grid=${variant}&bounded=${bounded}&readonly=${readOnly}`);
  await page.locator("#gallery-grid-table").getByRole("grid").waitFor();
  if (variant === "page") await expect(page.getByRole("heading", { level: 1 })).toBeFocused();
}

export const gridActionBar = "#gallery-grid-table :is(footer, [data-sticky=true])";

export async function rowHeight(page: Page) {
  return page.getByRole("rowheader").first().evaluate(cell => cell.getBoundingClientRect().height);
}

export async function expectBoundedRows(page: Page) {
  const height = await rowHeight(page);
  const viewport = page.viewportSize()!.height;
  const maximum = Math.max(25, Math.ceil(viewport / height) + 1) + 10;
  expect(await page.getByRole("rowheader").count()).toBeLessThanOrEqual(maximum);
}

export async function expectWindowAt(page: Page, row: number) {
  await expect.poll(() => page.getByRole("rowheader").allTextContents()).toContain(String(row));
  await expectBoundedRows(page);
  // Check geometry, not just DOM presence: the rendered rows must cover the viewport.
  const coverage = await page.evaluate(() => {
    const wrapper = document.getElementById("scroller")!;
    const bounds = wrapper.getBoundingClientRect();
    const top = Math.max(0, bounds.top + wrapper.clientTop);
    const bottom = Math.min(innerHeight, bounds.top + wrapper.clientTop + wrapper.clientHeight);
    const cells = [...wrapper.querySelectorAll('[role="rowheader"]')];
    const first = cells[0]!.getBoundingClientRect();
    const last = cells.at(-1)!.getBoundingClientRect();
    return { coversTop: first.top <= top, coversBottom: last.bottom >= bottom, visible: cells.some((cell) => {
      const rect = cell.getBoundingClientRect();
      return rect.bottom > top && rect.top < bottom;
    }) };
  });
  expect(coverage).toEqual({ coversTop: true, coversBottom: true, visible: true });
}

/** Onto the chosen cells where the cell is one of them, and otherwise with that cell chosen first: a paste goes where the keys are. */
export async function pasteClipboard(cell: Locator, values: Record<string, string>) {
  await cell.evaluate((element) => {
    if (element.ariaSelected !== "true" || !element.closest('[role="grid"]')!.contains(document.activeElement)) (element as HTMLElement).focus();
  });
  await cell.evaluate((element, contents) => {
    const data = new DataTransfer();
    for (const [type, value] of Object.entries(contents)) data.setData(type, value);
    const event = new ClipboardEvent("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: data });
    element.dispatchEvent(event);
  }, values);
}

/** The list is read again after a colleague recorded something else of one person, or took them out of it. */
export const readAgain = (page: Page, detail: { id: string; job: string | null } | { id: string; gone: true }) =>
  page.evaluate((changed) => { window.dispatchEvent(new CustomEvent("grid-fixture-read", { detail: changed })); }, detail);

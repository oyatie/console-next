// SPDX-License-Identifier: LicenseRef-Proprietary
import { loadCatalog, t } from "@console/i18n";
import { expect, test, type Page } from "@playwright/test";
import { expectAxe, fits } from "../a11y";
import { employees, facets } from "../mock/fixtures";
import { mockRoute } from "../mock/route";
import { mockScreen } from "../mock/screen";
import { screens } from "./registry";

test.beforeAll(() => loadCatalog("ko"));

async function directory(page: Page, holdSort = false) {
  const fixture = await mockScreen(page, screens[1], "large");
  const rows = employees(fixture.count);
  const requests: URLSearchParams[] = [];
  let release!: () => void;
  const held = new Promise<void>(resolve => { release = resolve; });
  await mockRoute(page, "get", "/api/v1/employees", async request => {
    const query = new URL(request.url()).searchParams;
    requests.push(query);
    const reviewed = query.has("contract_ending_before") || query.has("register_review_required");
    const matching = query.has("search") ? [] : reviewed ? rows.slice(-250) : rows;
    if (reviewed || (holdSort && query.get("sort") !== "name")) await held;
    const cursor = query.get("cursor");
    const offset = cursor ? matching.findIndex(row => row.id === cursor) + 1 : 0;
    const limit = Number(query.get("limit")), end = offset + limit;
    return { status: 200, json: { items: matching.slice(offset, end), total: matching.length, offset, limit,
      next_cursor: end < matching.length ? matching[end - 1]!.id : null } };
  });
  await mockRoute(page, "get", "/api/v1/employees/facets", request => {
    const query = new URL(request.url()).searchParams;
    const result = facets(query.has("search") ? 0 : query.has("register_review_required") ? 250 : fixture.count);
    return { status: 200, json: { ...result, review: { ...result.review, identity_review_required: 250, register_review_required: 250, contract_ending_before: 250 } } };
  });
  return { ...fixture, requests, release };
}

for (const width of [1440, 390]) for (const theme of ["light", "dark"]) {
  test(`directory search stays out of the address and reset clears it ${width} ${theme} @ui-state`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await page.addInitScript(value => localStorage.setItem("console.theme", value), theme);
    const fixture = await directory(page);
    await page.goto("/people");
    const grid = page.getByRole("grid", { name: t("people.table"), exact: true });
    const rows = grid.getByRole("rowheader").filter({ hasText: /UI-\d+/ });
    const reset = page.getByRole("button", { name: t("people.filter.reset"), exact: true });
    await expect(rows.first()).toBeVisible();
    await expect(reset).toHaveCount(0);
    await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
    expect(await grid.getByRole("row").count()).toBeLessThan(60);
    await grid.evaluate(el => { el.scrollTop = el.scrollHeight; });
    await expect.poll(() => fixture.requests.some(query => query.has("cursor"))).toBe(true);
    // Found by role so the rest runs in either style; the shared name is held softly (Console names it otherwise).
    const find = page.getByRole("main").getByRole("searchbox");
    await expect.soft(page.getByRole("searchbox", { name: t("roster.find") }), "the roster search carries the shared name").toHaveCount(1);
    await find.fill("Nobody");
    await find.press("Enter");
    await expect(page.getByText(t("roster.empty.q", { q: "Nobody" }), { exact: true })).toBeVisible();
    await expect(page).not.toHaveURL(/Nobody|search=/);
    await expect(reset).toHaveCount(1);
    await reset.click();
    await expect(page.getByRole("heading", { level: 1 })).toBeFocused();
    await expect(find).toHaveValue("");
    await expect(rows.first()).toBeVisible();
    await fits(page, `directory search ${width} ${theme}`);
    await expectAxe(page, `directory search ${width} ${theme}`);
    expect(fixture.unexpected).toEqual([]);
  });

  test(`directory keeps rows during a sort read ${width} ${theme} @ui-state`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await page.addInitScript(value => localStorage.setItem("console.theme", value), theme);
    const fixture = await directory(page, true);
    await page.goto("/people");
    const grid = page.getByRole("grid", { name: t("people.table"), exact: true });
    const rows = grid.getByRole("rowheader").filter({ hasText: /UI-\d+/ });
    await expect(rows.first()).toBeVisible();
    const before = await rows.allTextContents();
    expect(before.length).toBeGreaterThan(0);
    if (width === 390) await page.getByRole("combobox", { name: t("uiLongTable.sort"), exact: true }).selectOption({ label: t("people.col.number") });
    else await grid.getByRole("columnheader", { name: t("people.col.number"), exact: true }).click();
    await expect.poll(() => fixture.requests.some(query => query.get("sort") === "employee_number")).toBe(true);
    // The rows shown stay while the sort read is held; a virtual list may draw more below them as it measures.
    await expect.poll(async () => (await rows.allTextContents()).slice(0, before.length)).toEqual(before);
    await expect(grid.getByText(t("uiLongTable.loading"), { exact: true })).toHaveCount(0);
    await grid.evaluate(el => { el.scrollTop = el.scrollHeight; });
    await expect(grid.getByText(t("uiLongTable.loadingMore"), { exact: true })).toHaveCount(0);
    expect(fixture.requests.filter(query => query.get("sort") === "employee_number" && query.has("cursor"))).toHaveLength(0);
    const sorted = page.waitForResponse(response => new URL(response.url()).searchParams.get("sort") === "employee_number");
    fixture.release();
    expect((await sorted).ok()).toBe(true);
    // A new order opens at its top, wherever the previous rows were scrolled while it was read. The mock serves one
    // order for every sort, so the sorted page opens on the same first row.
    await expect(rows.first()).toHaveText(before[0]!);
    await expect.poll(() => grid.evaluate(el => el.scrollTop)).toBe(0);
    await expect(page).toHaveURL(/sort=employee_number/);
    await fits(page, `directory sorting ${width} ${theme}`);
    await expectAxe(page, `directory sorting ${width} ${theme}`);
    await test.info().attach(`directory-${width}-${theme}`, { body: await page.screenshot({ path: test.info().outputPath("directory.png"), fullPage: true }), contentType: "image/png" });
    expect(fixture.unexpected).toEqual([]);
  });
}

// The list reads on as it scrolls (owner, 2026-12-16): the index bar shows the filter's total, with no range or pager.
test("directory index bar shows the filter's total with no range or pager at 1440 in console @ui-state", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const fixture = await directory(page);
  await page.goto("/people");
  await expect(page.getByRole("grid", { name: t("people.table"), exact: true })).toBeVisible();
  const indexBar = page.getByRole("region", { name: t("people.index.label"), exact: true });
  await expect(indexBar.getByText(t("people.index.total", { total: fixture.count }), { exact: true })).toBeVisible();
  // Its only buttons are the fourteen initial consonants: no pager.
  await expect(indexBar.getByRole("button")).toHaveCount(14);
  await expect(page.getByRole("note", { name: t("roster.foot.label") })).toHaveCount(0);
  expect(fixture.unexpected).toEqual([]);
});

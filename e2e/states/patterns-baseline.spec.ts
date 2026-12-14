// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { employees, id } from "../mock/fixtures";
import { mockRoute } from "../mock/route";
import { mockScreen } from "../mock/screen";
import { screens } from "./registry";

test.beforeAll(() => loadCatalog("ko"));

// Console's roster keeps its people search mounted through a failure, so the shortcut opens it before and after retry.
test("the roster search shortcut returns to people search after a successful retry in console @ui-state", async ({ page }) => {
  const fixture = await mockScreen(page, screens.find(screen => screen.key === "people")!, "failed");
  try {
    await page.goto("/people");
    const retry = page.getByRole("button", { name: t("common.retry"), exact: true });
    await expect(retry).toBeVisible({ timeout: 20_000 });
    await page.keyboard.press("ControlOrMeta+k");
    await expect(page.getByRole("dialog", { name: t("peopleJump.label"), exact: true })).toBeVisible();
    await page.keyboard.press("Escape");

    const items = employees(fixture.count);
    await mockRoute(page, "get", "/api/v1/employees", { status: 200, json: { items, total: items.length, offset: 0, limit: 100, next_cursor: null } });
    await retry.click();
    await expect(page.getByRole("grid", { name: t("people.table") })).toBeVisible();
    await page.keyboard.press("ControlOrMeta+k");
    await expect(page.getByRole("dialog", { name: t("peopleJump.label"), exact: true })).toBeVisible();
    expect(fixture.unexpected).toEqual([]);
  } finally { fixture.release(); }
});

test("the first-run roster ignores selected-pane URLs at 390px @ui-state", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 900 });
  const fixture = await mockScreen(page, screens.find(screen => screen.key === "people")!, "empty");
  try {
    await page.goto(`/people?sel=${id(10)}&sel2=${id(20)}`);
    const main = page.getByRole("main");
    await expect(main.getByRole("heading", { name: t("roster.first.title"), exact: true })).toBeVisible();
    await expect(main.getByRole("complementary")).toHaveCount(0);
    expect(fixture.unexpected).toEqual([]);
  } finally { fixture.release(); }
});

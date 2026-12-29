// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { LIFECYCLE_EVENT, label } from "../../apps/web/src/lib/labels";
import { todayKst } from "../../apps/web/src/lib/pure/today";
import { commitLabel } from "../../apps/web/src/ui/composer/actions";
import { test } from "../locale-fixture";
import { setupConsoleSaeonPeople } from "./people-saeon";
import { mockRoute } from "./route";
import { saeonFilterEmployees } from "./saeon";

test.beforeAll(() => loadCatalog("ko"));

for (const width of [1440, 390] as const) test(`the ticked people stay put and stay ticked until something is saved (${width}px)`, async ({ page }) => {
  await page.setViewportSize({ width, height: width === 390 ? 844 : 900 });
  await setupConsoleSaeonPeople(page, { canManage: true });
  await page.goto("/people");
  const main = page.getByRole("main"), rows = main.locator('[role="row"][data-row-id]');
  const tick = (i: number) => rows.nth(i).locator("label", { has: page.getByRole("checkbox") });
  const places = () => rows.evaluateAll((all) => Object.fromEntries(all.map((row) => [(row as HTMLElement).dataset.rowId, row.getBoundingClientRect().top])));
  const ticked = async () => {
    await expect(rows.nth(1).getByRole("checkbox")).toBeChecked();
    await expect(rows.nth(2).getByRole("checkbox")).toBeChecked();
    await expect(rows.nth(3).getByRole("checkbox")).not.toBeChecked();
  };
  await expect(rows.nth(3)).toBeVisible();

  // Two presses, both aimed before the first one, at rows clear of the bar's place at the bottom edge.
  await rows.nth(1).evaluate((row) => row.scrollIntoView({ block: "center" }));
  const before = await places(), first = (await tick(1).boundingBox())!, second = (await tick(2).boundingBox())!;
  await page.mouse.click(first.x + first.width / 2, first.y + first.height / 2);
  const said = (count: number) => page.getByRole("status").filter({ hasText: t("uiLongTable.selection.ids", { count, unit: "person" }) });
  await expect(said(1)).toBeInViewport({ ratio: 1 });
  const now = await places();
  expect(Object.keys(before).filter((id) => id in now).map((id) => now[id]! - before[id]!).filter(Boolean)).toEqual([]);
  await page.mouse.click(second.x + second.width / 2, second.y + second.height / 2);
  await expect(said(2)).toBeVisible();
  await ticked();

  // Looked at and left unsaved, the workspace gives the people back: by the page's own tab, and by Back.
  const bulk = main.getByRole("button", { name: t("people.bulk.open", { count: 2 }), exact: true });
  await bulk.click();
  await expect(main.getByRole("heading", { name: t("bulk.page.where"), exact: true })).toBeVisible();
  await main.getByRole("navigation", { name: t("roster.head.title"), exact: true }).getByRole("link").first().click();
  await ticked();
  await bulk.click();
  await expect(main.getByRole("heading", { name: t("bulk.page.where"), exact: true })).toBeVisible();
  await page.goBack();
  await ticked();
  await main.getByRole("button", { name: t("bulkGrid.open", { count: 2 }), exact: true }).click();
  await expect(page).toHaveURL(/\/people\/grid/);
  await page.goBack();
  await ticked();
});

test("an act on people out of sight names them, and after a save nobody is ticked", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await setupConsoleSaeonPeople(page, { canManage: true });
  const lines: string[] = [];
  await mockRoute(page, "post", "/api/v1/change-sets", { status: 200, json: { id: "00000000-0000-4000-8000-000000000001", intent: "TRANSFER", lines: [] } as never });
  await mockRoute(page, "post", "/api/v1/change-sets/{id}/lines", (req) => {
    lines.push((req.postDataJSON() as { employee_id: string }).employee_id);
    return { status: 200, json: {} as never };
  });
  await mockRoute(page, "post", "/api/v1/change-sets/{id}/commit", () => ({ status: 200, json: { batch_id: "00000000-0000-4000-8000-000000000001", items: lines.map((employee_id) => ({ employee_id, state: "SCHEDULED" })) } as never }));
  const employer = saeonFilterEmployees(new URLSearchParams({ limit: "1000" })).items[0]!.legal_entity_id;
  // The shared roster has no search of its own.
  await mockRoute(page, "get", "/api/v1/employees", (req) => {
    const params = new URL(req.url()).searchParams, q = params.get("search"), read = saeonFilterEmployees(params);
    // Everyone works for one employer here, so one place can take them both.
    const all = read.items.map((e) => ({ ...e, legal_entity_id: employer })), items = q ? all.filter((e) => e.name.includes(q)) : all;
    return { status: 200, json: { ...read, items, ...(q ? { total: items.length, next_cursor: null } : {}) } };
  });
  await page.goto("/people");
  const main = page.getByRole("main"), rows = main.locator('[role="row"][data-row-id]');
  await expect(rows.nth(3)).toBeVisible();
  const names = await Promise.all([1, 2, 3].map((i) => rows.nth(i).getByRole("rowheader").first().innerText().then((text) => text.split("\n")[0]!.trim())));
  for (const i of [1, 2]) await rows.nth(i).locator("label", { has: page.getByRole("checkbox") }).click();

  // Somebody else is looked for: the sheet for the two says who they are.
  const find = main.getByRole("searchbox", { name: t("roster.find"), exact: true });
  await find.fill(names[2]!);
  await expect(main.getByRole("button", { name: t("roster.selection.dropHidden", { count: 2 }), exact: true })).toBeVisible();
  await page.locator("#crud-roster-bulk-exit").click();
  const sheet = page.getByRole("dialog", { name: t("crud.bulkExit.title", { count: 2 }) });
  await expect(sheet.getByText(t("roster.selection.unseen", { names: names.slice(0, 2).join(", "), named: 2, more: 0 }), { exact: true })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(sheet).toHaveCount(0);
  await find.fill("");
  await expect(rows.nth(1).getByRole("checkbox")).toBeChecked();

  // Saved for them, and back in the list.
  await main.getByRole("button", { name: t("people.bulk.open", { count: 2 }), exact: true }).click();
  await main.getByRole("button", { name: label(LIFECYCLE_EVENT, "TRANSFER"), exact: true }).click();
  await main.getByRole("listbox", { name: t("bulk.page.where") }).getByRole("option", { disabled: false }).first().click();
  await main.getByRole("textbox", { name: t("bulk.page.date") }).fill(todayKst(new Date(Date.now() + 7 * 86_400_000)));
  await main.getByRole("textbox", { name: t("bulk.page.memo") }).fill("Reorganisation");
  await main.getByRole("button", { name: commitLabel({ kind: "TRANSFER", mode: "schedule", count: 2 }), exact: true }).click();
  await expect(main.getByRole("button", { name: t("bulk.rescind.open", { count: 2 }), exact: true })).toBeVisible();
  await page.goBack();
  await expect(rows.nth(1).getByRole("checkbox")).toBeVisible();
  await expect(rows.getByRole("checkbox", { checked: true })).toHaveCount(0);
});

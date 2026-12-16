import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { go, routeReady } from "./flows";
import { openUnit } from "./helpers/structure";
import { setupCompany } from "./setup-flows";
import { openTenant } from "./helpers/tenant";
import { addDepartments, box, receipt } from "./structure-flows";

// The chart's receipt belongs to the latest action. In setup a department nobody is in is deleted from its panel at
// once, with no sheet: its own receipt replaces the earlier one, so the undo there reverses the delete and never an
// older change silently. regression: the earlier receipt once stayed docked after a delete from the panel.
test.beforeAll(() => loadCatalog("ko"));

test("regression: a delete from the panel in setup takes the chart's receipt, and its undo brings the department back", { tag: ["@regression", "@org"] }, async ({ browser }) => {
  const admin = await openTenant(browser, "receipt13", "영수회사");
  await setupCompany(admin, "영수회사", "본사");
  await go(admin, "/org");
  await addDepartments(admin, "본사", ["임시팀"]);
  await addDepartments(admin, "본사", ["개발팀"]);
  await expect(receipt(admin).first()).toContainText("개발팀");

  const p = await openUnit(admin, "임시팀");
  await p.locator("#act-dept-delete").click();
  await expect(admin.getByRole("dialog")).toHaveCount(0);
  await expect(box(admin, "임시팀")).toHaveCount(0);
  // The older receipt gave way to the delete's own; what it recorded stays.
  await expect(receipt(admin)).toHaveCount(1);
  await expect(receipt(admin)).toContainText(t("structure.receipt.deleted", { name: "임시팀" }));
  await expect(box(admin, "개발팀")).toBeVisible();
  await receipt(admin).getByRole("button", { name: t("uiReceipt.undoApplied") }).click();
  await expect(box(admin, "임시팀")).toBeVisible();
  await expect(box(admin, "개발팀")).toBeVisible();
});

// The deleted unit's panel closes without re-reading the unit.
test("a delete never re-reads the deleted unit", { tag: ["@regression", "@org"] }, async ({ browser }) => {
  const admin = await openTenant(browser, "receipt13b", "영수회사");
  await setupCompany(admin, "영수회사", "본사");
  await go(admin, "/org");
  await addDepartments(admin, "본사", ["임시팀"]);
  const missing: string[] = [];
  admin.on("response", (r) => {
    if (r.status() === 404 && /\/org-structure\/units\/|\/org-units\//.test(r.url())) missing.push(r.url());
  });
  const p = await openUnit(admin, "임시팀");
  await p.locator("#act-dept-delete").click();
  await expect(box(admin, "임시팀")).toHaveCount(0);
  await routeReady(admin, "/org");
  expect(missing).toEqual([]);
});

// SPDX-License-Identifier: LicenseRef-Proprietary
import ExcelJS from "exceljs";
import { expect, test, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { expectAccessible } from "./a11y";
import { go, registerEmployee } from "./flows";
import { openUnit, panel } from "./helpers/structure";
import { tenantInSetup } from "./setup-flows";

// How a first setup goes: the departments first, the people second, and the same sheet once more for the heads. The
// first time nobody has the head's employee number yet; the last time every department stands already.

const SITE = "Main Office";
const HEAD = ["workplace", "department", "department code", "head employee number"];
test.beforeAll(() => loadCatalog("ko"));

/** Reads the sheet up to its preview. */
async function preview(page: Page, rows: string[][]) {
  const wb = new ExcelJS.Workbook();
  const ws = wb.addWorksheet("Org");
  for (const r of [HEAD, ...rows]) ws.addRow(r);
  await go(page, "/org/import");
  await page.locator("input[type=file]").setInputFiles({ name: "org.xlsx", mimeType: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", buffer: Buffer.from(await wb.xlsx.writeBuffer()) });
  await page.getByRole("button", { name: t("orgBulk.import.next.values") }).click();
  await page.getByRole("button", { name: t("orgBulk.import.next.preview") }).click();
}
const apply = (page: Page, count: number) => page.getByRole("button", { name: t("orgBulk.import.apply", { count }), exact: true }).click();
const receipt = (page: Page, text: string) => page.getByRole("main").getByRole("status").filter({ hasText: text });

test("a sheet of departments read again after the people gives each department its head @org", async ({ browser }) => {
  const { admin: page } = await tenantInSetup(browser, "orgimpheads", "Saeon Heads", false, SITE);
  const rows = [[SITE, "Finance", "FIN", "7001"], [SITE, "Sales", "SAL", "7002"]];

  await preview(page, rows);
  await expect(page.getByText(t("orgBulk.import.error.headUnknown", { line: 2, name: "7001" }))).toBeVisible();
  await page.getByRole("button", { name: t("orgBulk.import.headless", { count: 2 }) }).click();
  await apply(page, 2);
  await expect(receipt(page, t("orgBulk.import.done", { sites: 0, depts: 2, changes: 0 }))).toBeVisible();

  await registerEmployee(page, { name: "Avery Finance", number: "7001", unit: "Finance" });
  await registerEmployee(page, { name: "Blake Sales", number: "7002", unit: "Sales" });

  await preview(page, rows);
  const change = (from: string, to: string) => t("orgBulk.plan.change", { field: "dept_head", had: from ? "yes" : "no", from, to });
  await expect(page.getByText(change("", "Avery Finance (7001)"), { exact: true })).toBeVisible();
  await expect(page.getByText(t("orgBulk.import.previewFoot.changes", { count: 2 }))).toBeVisible();
  await expectAccessible(page, "org import: heads of standing departments");
  await apply(page, 2);
  await expect(receipt(page, t("orgBulk.import.doneChanges", { count: 2 }))).toBeVisible();
  await go(page, "/org");
  await openUnit(page, "Finance");
  await expect(panel(page, "Finance")).toContainText("Avery Finance");
  await expect(panel(page, "Finance")).toContainText("FIN");

  // Another head is a change from the present one; the sheet as it stands has nothing new for Sales.
  await preview(page, [[SITE, "Finance", "FIN", "7002"], rows[1]!]);
  await expect(page.getByRole("checkbox", { name: change("Avery Finance", "Blake Sales (7002)") })).toBeChecked();
  await apply(page, 1);
  const done = receipt(page, t("orgBulk.import.doneChanges", { count: 1 }));
  await done.getByRole("button", { name: t("orgBulk.undo"), exact: true }).click();
  await expect(receipt(page, t("orgBulk.undone"))).toBeVisible();
  await go(page, "/org");
  await openUnit(page, "Finance");
  await expect(panel(page, "Finance")).toContainText("Avery Finance");
});

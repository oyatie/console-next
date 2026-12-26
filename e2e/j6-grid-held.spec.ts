// SPDX-License-Identifier: LicenseRef-Proprietary
// A bulk edit by the only person who may correct: a changed hire date needs their passkey. Without it the other cells
// are saved and the date is held, named and still in the grid; with it the date is saved too. Synthetic data.
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { expectAccessible } from "./a11y";
import { go, registerEmployee } from "./flows";
import { SETUP_DEPARTMENT, startOperations, tenantInSetup } from "./setup-flows";
import { apiOf, bearerOf } from "./helpers/api";

test.beforeAll(() => loadCatalog("ko"));

test("a sole holder's bulk edit saves the rest when the passkey is cancelled, and the held hire date with it", { tag: ["@hr", "@regression"] }, async ({ browser }) => {
  test.setTimeout(240_000);
  const { admin } = await tenantInSetup(browser, "gridheld", "Grid Held Co", false, "Grid Held HQ", "none");
  await startOperations(admin);
  const api = apiOf(admin, bearerOf(admin));
  await registerEmployee(admin, { name: "Hana Held", number: "GH-0001", unit: SETUP_DEPARTMENT });
  const read = async () => ((await (await api("/employees?employee_number=GH-0001")).json()) as { items: { hire_date: string; job?: string }[] }).items[0]!;
  const before = await read();

  await go(admin, "/people");
  await admin.getByRole("row", { name: /Hana Held/ }).locator("label", { has: admin.getByRole("checkbox") }).click();
  await admin.getByRole("button", { name: t("bulkGrid.open", { count: 1 }) }).click();
  await admin.getByRole("button", { name: t("bulkGrid.columns", { n: 3 }) }).click();
  const columns = admin.getByRole("dialog", { name: t("bulkGrid.pick.title") });
  // Its label ends in a tag, and another column's name ends in the same words.
  await columns.locator("label").filter({ hasText: new RegExp(`^${t("bulkGrid.field.hire_date")}`) }).click();
  await admin.keyboard.press("Escape");
  const cell = (field: "job" | "hire_date") => admin.getByRole("gridcell", { name: t("bulkGrid.cell", { row: 1, field: t(`bulkGrid.field.${field}`) }) });
  const type = async (field: "job" | "hire_date", value: string) => {
    await cell(field).click();
    await admin.keyboard.type(value);
    await admin.keyboard.press("Enter");
  };
  await type("job", "Welding");
  await type("hire_date", "2024-01-15");
  await admin.getByRole("button", { name: t("bulkGrid.toCheckClean") }).click();
  const main = admin.getByRole("main");
  await expect(main.getByText(t("bulkGrid.stepUp"))).toBeVisible();
  await expectAccessible(admin, "bulk edit: the check of a sole holder");
  await main.getByRole("radiogroup").getByRole("radio").first().locator("xpath=ancestor::label[1]").click();

  // The passkey prompt dismissed, as pressing Cancel does.
  await admin.evaluate(() => {
    const own = navigator.credentials.get.bind(navigator.credentials);
    let once = true;
    navigator.credentials.get = (options) => once ? ((once = false), Promise.reject(new DOMException("dismissed", "NotAllowedError"))) : own(options);
  });
  const commit = admin.getByRole("button", { name: t("bulkGrid.commit", { n: 1, cells: 2 }) });
  await commit.click();
  await expect(main.getByText(t("bulkGrid.done.nextHeld", { n: 1 }))).toBeVisible();
  await expectAccessible(admin, "bulk edit: a cell held for the passkey");
  expect(await read()).toMatchObject({ job: "Welding", hire_date: before.hire_date });

  await admin.getByRole("button", { name: t("bulkGrid.done.again", { n: 1 }) }).click();
  await expect(cell("hire_date")).toContainText("2024-01-15");
  await admin.getByRole("button", { name: t("bulkGrid.toCheckClean") }).click();
  await admin.getByRole("button", { name: t("bulkGrid.commit", { n: 1, cells: 1 }) }).click();
  await expect(main.getByText(t("bulkGrid.done.nextNone"))).toBeVisible();
  expect((await read()).hire_date).toBe("2024-01-15");
});

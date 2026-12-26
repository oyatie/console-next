// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Browser, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { go, kstDate } from "../flows";
import { startOperations, tenantInSetup } from "../setup-flows";
import { apiOf, bearerOf, headcount } from "../helpers/api";
import { chooseWorkbook, confirmImportColumns } from "../helpers/import";
import { importRows } from "../helpers/roster-import";
import { rosterXlsx } from "../workbook";

// A second file chosen after the first was read: on both import pages only the file on screen is brought in, and what
// the first one was checked or ticked for counts for nothing.

const COMPANY = "Synthetic Works";
const SITE = "Main site";
const HIRED = "2024-03-02";
const person = (number: string, name: string) => [number, name, "", "", HIRED];
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });

test.beforeAll(() => loadCatalog("ko"));

async function company(browser: Browser, slug: string, live: boolean) {
  const { admin } = await tenantInSetup(browser, slug, COMPANY, false, SITE);
  if (live) await startOperations(admin);
  const bearer = bearerOf(admin);
  await go(admin, "/people");
  await expect.poll(bearer).not.toBe("");
  return { admin, bearer, api: apiOf(admin, bearer) };
}

test("attendance import: a file chosen after the first was checked and ticked is read, checked and ticked by itself", { tag: ["@hr", "@negative"] }, async ({ browser }) => {
  test.setTimeout(120_000);
  const { admin, bearer, api } = await company(browser, "leftattendance", true);
  await importRows(admin, bearer(), COMPANY, [person("A-001", "Synthetic One"), person("A-002", "Synthetic Two")]);

  await go(admin, "/attendance?tab=import");
  for (const [field, date] of [["periodStart", kstDate(-3)], ["periodEnd", kstDate(0)]] as const) {
    const box = admin.getByRole("textbox", { name: t(`attendance.import.${field}`) });
    await box.fill(date);
    await box.press("Tab");
  }
  const upload = button(admin, t("attendance.import.uploadAction"));
  const check = button(admin, t("attendance.import.dryRunAction"));
  const apply = button(admin, t("attendance.import.applyAction"));
  const tick = admin.getByRole("checkbox", { name: t("attendance.import.checklistAck") });
  const choose = async (name: string, number: string, employee: string) => {
    const buffer = Buffer.from(`employee_number,employee_name,branch,work_date,check_in,check_out,work_minutes\n${number},${employee},${SITE},${kstDate(-1)},09:00,18:00,480\n`);
    await admin.locator("input[type=file]").setInputFiles({ name, mimeType: "text/csv", buffer });
    await expect(admin.getByText(name, { exact: true })).toBeVisible();
  };
  const confirm = async () => {
    await admin.getByText(t("attendance.import.checklistAck")).click();
    await expect(tick).toBeChecked();
  };

  await choose("first.csv", "A-001", "Synthetic One");
  await upload.click();
  await check.click();
  await confirm();
  await expect(apply).toBeEnabled();

  await choose("second.csv", "A-002", "Synthetic Two");
  for (const gone of [check, tick, apply]) await expect(gone).toHaveCount(0);

  await upload.click();
  await check.click();
  await expect(tick).not.toBeChecked();
  await confirm();
  await apply.click();
  await expect(admin.getByText(t("attendance.import.appliedReceipt", { inserted: 1, held: 0, there: 0 })).first()).toBeVisible();
  const { items } = (await (await api("/hr/attendance-import/summary")).json()) as { items: { source_filename: string; status: string }[] };
  expect(Object.fromEntries(items.map((run) => [run.source_filename, run.status]))).toEqual({ "first.csv": "DRY_RUN", "second.csv": "APPLIED" });
  await admin.context().close();
});

test("employee import: a check that ends after its file was left never brings that file in", { tag: ["@hr", "@negative"] }, async ({ browser }) => {
  test.setTimeout(120_000);
  const { admin, api } = await company(browser, "leftroster", false);
  const before = await headcount(api);
  const read = async (name: string, rows: string[][]) => {
    await chooseWorkbook(admin, name, await rosterXlsx(COMPANY, rows));
    await button(admin, t("import.preview")).click();
    await confirmImportColumns(admin);
  };
  const check = button(admin, t("import.dryRun"));

  await go(admin, "/people/import");
  await read("first.xlsx", [person("B-001", "Synthetic One"), person("B-002", "Synthetic Two")]);
  // The first file's check is held back until the second file is on screen.
  let release = () => {};
  const left = new Promise<void>((resolve) => (release = resolve));
  const checked = new Promise<void>((resolve) => {
    void admin.route("**/employees/import/*/dry-run", async (route) => {
      const response = await route.fetch();
      resolve();
      await left;
      // The page may have given this request up when its file was left.
      await route.fulfill({ response }).catch(() => {});
    });
  });
  const held = admin.waitForRequest((request) => request.url().endsWith("/dry-run"));
  await check.click();
  await checked;

  await read("second.xlsx", [person("B-003", "Synthetic Three")]);
  release();
  await (await (await held).response())?.finished();
  await expect(admin.locator('[aria-current="step"]')).toHaveText(t("import.step.preview"));
  await check.click();
  await button(admin, t("import.apply", { insert: 1, update: 0 })).click();
  await expect(admin.getByRole("heading", { name: t("import.done.title") })).toBeVisible();

  expect(await headcount(api)).toBe(before + 1);
  const { items } = (await (await api("/employees?limit=50")).json()) as { items: { employee_number: string | null }[] };
  expect(items.map((one) => one.employee_number).filter((number) => number?.startsWith("B-"))).toEqual(["B-003"]);
  await admin.context().close();
});

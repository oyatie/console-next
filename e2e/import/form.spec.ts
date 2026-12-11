// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFile } from "node:fs/promises";
import { loadCatalog, t } from "@console/i18n";
import type { components } from "@console/api";
import { expect, test } from "@playwright/test";
import ExcelJS from "exceljs";
import { ko } from "../../packages/i18n/src/catalogs/ko";
import { expectAccessible } from "../a11y";
import { go } from "../flows";
import { SETUP_DEPARTMENT, tenantInSetup } from "../setup-flows";
import { apiOf, bearerOf } from "../helpers/api";
import { chooseWorkbook } from "../helpers/import";
import { rrnFor } from "../helpers/import-layouts";
import { gridRow, queue, settled } from "../helpers/import-queue";

type Form = components["schemas"]["EmployeeImportForm"];
type Preview = components["schemas"]["EmployeeImportPreviewResponse"];

// The form the server writes, filled in Excel's place and uploaded as it came: every column is the form's, read by its
// key, and one action confirms the sheet. A person without a hire date still comes in.

test("the import form downloads in Korean, comes back filled with every column mapped, and one action confirms it", { tag: ["@hr"] }, async ({ browser }) => {
  test.setTimeout(240_000);
  await loadCatalog("ko");
  const { admin } = await tenantInSetup(browser, "importform", "Form Trading Co", false, "Form Trading HQ");
  const bearer = bearerOf(admin);
  const api = apiOf(admin, bearer);
  await go(admin, "/people/import");
  // As the console asks: in the language the screen is in.
  const form = (await (await admin.request.get("/api/v1/employees/import/form", { headers: { authorization: bearer(), "accept-language": "ko" } })).json()) as Form;
  expect(form.locale).toBe("ko");
  expect(form.units).toContain(SETUP_DEPARTMENT);
  const download = admin.waitForEvent("download");
  await admin.getByRole("button", { name: ko["import.form.download"] }).click();
  const file = await download;
  expect(file.suggestedFilename()).toBe(ko["import.form.file"]);

  const book = new ExcelJS.Workbook();
  await book.xlsx.load(await readFile(await file.path()) as unknown as ExcelJS.Buffer);
  const roster = book.worksheets.find((s) => s.state === "visible")!;
  expect((roster.getRow(1).values as unknown[]).slice(1)).toEqual(form.columns.map((c) => c.header));
  const at = (key: string) => form.columns.findIndex((c) => c.key === key) + 1;
  const people = [
    { name: "Faye Form", number: "FM-0001", hired: "2024-03-04" },
    { name: "Finn Form", number: "FM-0002", hired: "" },
  ];
  people.forEach((p, i) => {
    const row = roster.getRow(i + 2);
    row.getCell(at("name")).value = p.name;
    row.getCell(at("rrn")).value = rrnFor(`form:${p.number}`);
    row.getCell(at("employee_number")).value = p.number;
    if (p.hired) row.getCell(at("hire_date")).value = p.hired;
    row.getCell(at("org_unit")).value = SETUP_DEPARTMENT;
  });

  await chooseWorkbook(admin, ko["import.form.file"], Buffer.from(await book.xlsx.writeBuffer()));
  const read = admin.waitForResponse((r) => r.request().method() === "POST" && r.url().endsWith("/employees/import/preview"));
  await admin.getByRole("button", { name: ko["import.preview"] }).click();
  const first = (await (await read).json()) as Preview;
  // Only the roster is offered; the instructions and the form's own sheets are not.
  expect(first.sheets.map((s) => s.name)).toEqual([roster.name]);
  expect(first.sheets[0]!.columns!.map((c) => [c.target, c.source])).toEqual(form.columns.map((c) => [c.key, "form"]));

  const confirm = admin.getByRole("button", { name: t("importSheet.confirmSaved", { count: 1 }) });
  await expectAccessible(admin, "import form: one confirmation");
  const confirmed = admin.waitForResponse((r) => r.request().method() === "POST" && r.url().endsWith("/employees/import/preview"));
  await confirm.click();
  expect((await confirmed).ok()).toBe(true);
  await admin.getByRole("button", { name: ko["import.dryRun"] }).click();
  await settled(admin);
  await expect(await gridRow(queue(admin), ko["importReview.reason.missing_hire_date"])).not.toContainText(ko["importReview.blocking"]);
  const apply = admin.getByRole("button", { name: t("import.apply", { insert: 2, update: 0 }) });
  await expect(apply).toBeEnabled();
  await apply.click();
  await expect(admin.getByRole("heading", { name: ko["import.done.title"] })).toBeVisible({ timeout: 60_000 });
  const undated = ((await (await api("/employees?employee_number=FM-0002")).json()) as { items: { hire_date?: string | null }[] }).items[0]!;
  expect(undated.hire_date ?? null).toBeNull();
});

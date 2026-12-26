// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFile } from "node:fs/promises";
import { loadCatalog, t } from "@console/i18n";
import type { components } from "@console/api";
import { expect, test } from "@playwright/test";
import ExcelJS from "exceljs";
import { ko } from "../../packages/i18n/src/catalogs/ko";
import { expectAccessible } from "../a11y";
import { go, vendorPage } from "../flows";
import { SETUP_DEPARTMENT, tenantInSetup } from "../setup-flows";
import { apiOf, bearerOf } from "../helpers/api";
import { chooseWorkbook } from "../helpers/import";
import { rrnFor } from "../helpers/import-layouts";
import { gridRow, queue, settled } from "../helpers/import-queue";

type Form = components["schemas"]["EmployeeImportForm"];
type Preview = components["schemas"]["EmployeeImportPreviewResponse"];

// The form the server writes, filled in Excel's place and uploaded as it came: every column is the form's, read by its
// key with no question, and its example people are never offered. A person without a hire date still comes in. Someone
// entered under the example's registration number does not, and comes back in the form to be corrected.

const open = async (bytes: Buffer) => {
  const book = new ExcelJS.Workbook();
  await book.xlsx.load(bytes as unknown as ExcelJS.Buffer);
  return book;
};
const texts = (sheet: ExcelJS.Worksheet, row: number) => (sheet.getRow(row).values as unknown[]).slice(1);

test("the import form comes back filled with every column mapped, and a row it leaves out comes back in the form to correct", { tag: ["@hr"] }, async ({ browser, request }) => {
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

  const book = await open(await readFile(await file.path()));
  const roster = book.worksheets.find((s) => s.state === "visible")!;
  const headers = form.columns.map((c) => c.header);
  expect(texts(roster, 1)).toEqual(headers);
  // The platform operator hands out the same form with nobody's departments in it, and its address needs no sign-in.
  const operator = await vendorPage(browser);
  await go(operator, "/platform");
  const handed = operator.waitForEvent("download");
  await operator.getByRole("button", { name: ko["tenants.employeeForm"], exact: true }).click();
  const shared = await open(await readFile(await (await handed).path()));
  expect((await request.get("/api/v1/employees/import/form/general")).status()).toBe(200);
  expect(texts(shared.worksheets[0]!, 1)).toEqual(headers);
  expect(JSON.stringify(shared.getWorksheet("console_lists")!.getSheetValues())).not.toContain(SETUP_DEPARTMENT);

  const at = (key: string) => form.columns.findIndex((c) => c.key === key) + 1;
  const exampleNumber = book.worksheets[2]!.getRow(3).getCell(at("rrn")).text;
  const people = [
    { name: "Faye Form", number: "FM-0001", hired: "2024-03-04", rrn: rrnFor("form:FM-0001") },
    { name: "Finn Form", number: "FM-0002", hired: "", rrn: rrnFor("form:FM-0002") },
    { name: "Flora Form", number: "FM-0003", hired: "2025-01-02", rrn: exampleNumber },
  ];
  people.forEach((p, i) => {
    const row = roster.getRow(i + 2);
    row.getCell(at("name")).value = p.name;
    row.getCell(at("rrn")).value = p.rrn;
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

  expect(first.sheets_needing_mapping).toBe(0);
  await expect(admin.getByRole("button", { name: t("importSheet.confirmSaved", { count: 1 }) })).toHaveCount(0);
  await expectAccessible(admin, "import form: mapped with no question");
  await admin.getByRole("button", { name: ko["import.dryRun"] }).click();
  await settled(admin);
  await expect(await gridRow(queue(admin), ko["importReview.reason.missing_hire_date"])).not.toContainText(ko["importReview.blocking"]);
  const apply = admin.getByRole("button", { name: t("import.apply", { insert: 2, update: 0 }) });
  await expect(apply).toBeEnabled();
  await apply.click();
  await expect(admin.getByRole("heading", { name: ko["import.done.title"] })).toBeVisible({ timeout: 60_000 });
  const undated = ((await (await api("/employees?employee_number=FM-0002")).json()) as { items: { hire_date?: string | null }[] }).items[0]!;
  expect(undated.hire_date ?? null).toBeNull();

  // The one left out comes back in the form, why first, and goes in once its number is corrected.
  const again = admin.waitForEvent("download");
  await admin.getByRole("button", { name: t("importReview.downloadSkipped", { count: 1 }) }).click();
  const back = await open(await readFile(await (await again).path()));
  const rows = back.worksheets[0]!;
  expect(texts(rows, 1).slice(1)).toEqual(headers);
  expect(rows.getRow(2).getCell(1).text).not.toBe("");
  expect(rows.getRow(2).getCell(at("name") + 1).text).toBe("Flora Form");
  expect(rows.getRow(3).getCell(at("name") + 1).text).toBe("");
  rows.getRow(2).getCell(at("rrn") + 1).value = rrnFor("form:FM-0003");
  await admin.getByRole("link", { name: ko["import.again"], exact: true }).click();
  await chooseWorkbook(admin, "employee-import-skipped.xlsx", Buffer.from(await back.xlsx.writeBuffer()));
  const reread = admin.waitForResponse((r) => r.request().method() === "POST" && r.url().endsWith("/employees/import/preview"));
  await admin.getByRole("button", { name: ko["import.preview"] }).click();
  const second = (await (await reread).json()) as Preview;
  expect(second.sheets_needing_mapping).toBe(0);
  expect(second.sheets.flatMap((s) => s.columns!.map((c) => c.target ?? null))).toEqual([null, ...form.columns.map((c) => c.key)]);
  await admin.getByRole("button", { name: ko["import.dryRun"] }).click();
  await settled(admin);
  await admin.getByRole("button", { name: t("import.apply", { insert: 1, update: 0 }) }).click();
  await expect(admin.getByRole("heading", { name: ko["import.done.title"] })).toBeVisible({ timeout: 60_000 });
  const corrected = (await (await api("/employees?employee_number=FM-0003")).json()) as { items: { hire_date?: string | null }[] };
  expect(corrected.items[0]!.hire_date).toBe("2025-01-02");
});

// SPDX-License-Identifier: LicenseRef-Proprietary
import { loadCatalog, t } from "@console/i18n";
import { ko } from "../../packages/i18n/src/catalogs/ko";
import { expect, test } from "@playwright/test";
import { expectAccessible } from "../a11y";
import { go } from "../flows";
import { SETUP_DEPARTMENT, tenantInSetup } from "../setup-flows";
import { apiOf, bearerOf } from "../helpers/api";
import { confirmImportColumns, chooseWorkbook, payPeriod } from "../helpers/import";
import { plain, workbook } from "../helpers/import-layouts";
import { gridRow, queue, settled } from "../helpers/import-queue";

// A person is a name and a registration number; the hire date can come later. A row without it comes in flagged,
// placed by its department, never blocking the apply or go-live, and the date is filled in afterwards.

type Employee = { id: string; hire_date?: string | null; org_unit_id?: string | null; workplace_id?: string | null };

test("a person without a hire date comes in flagged and placed by department, and neither the apply nor go-live waits for the date", { tag: ["@hr"] }, async ({ browser }) => {
  test.setTimeout(240_000);
  await loadCatalog("ko");
  const { admin } = await tenantInSetup(browser, "nohiredate", "No Hire Date Co", false, "No Hire Date HQ");
  const api = apiOf(admin, bearerOf(admin));
  await go(admin, "/people/import");
  await chooseWorkbook(admin, "roster.xlsx", await workbook([plain("Head office", [
    { number: "ND-0001", name: "Dana Dated", unit: SETUP_DEPARTMENT, position: "Staff", hired: "2024-03-04" },
    { number: "ND-0002", name: "Uma Undated", unit: SETUP_DEPARTMENT, position: "Staff", hired: "" },
  ])]));
  await payPeriod(admin);
  await admin.getByRole("button", { name: ko["import.preview"] }).click();
  await confirmImportColumns(admin);
  await admin.getByRole("button", { name: ko["import.dryRun"] }).click();
  await settled(admin);

  // The missing date is said, and it does not block.
  const flagged = await gridRow(queue(admin), ko["importReview.reason.missing_hire_date"]);
  await expect(flagged).not.toContainText(ko["importReview.blocking"]);
  await expectAccessible(admin, "import: a row without a hire date");
  const apply = admin.getByRole("button", { name: t("import.apply", { insert: 2, update: 0 }) });
  await expect(apply).toBeEnabled();
  await apply.click();
  await expect(admin.getByRole("heading", { name: ko["import.done.title"] })).toBeVisible({ timeout: 60_000 });

  const read = async (number: string) => ((await (await api(`/employees?employee_number=${number}`)).json()) as { items: Employee[] }).items[0]!;
  const undated = await read("ND-0002");
  expect(undated.hire_date ?? null).toBeNull();
  expect(undated.org_unit_id).toBeTruthy();
  expect(undated.workplace_id).toBeTruthy();

  // Go-live names nobody for the missing date.
  const preview = (await (await api("/onboarding/go-live/preview")).json()) as { blockers: { code: string; records: { id: string }[] }[] };
  expect(preview.blockers.filter((b) => b.records.some((r) => r.id === undated.id)).map((b) => b.code)).toEqual([]);
});

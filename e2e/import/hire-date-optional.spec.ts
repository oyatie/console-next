// SPDX-License-Identifier: LicenseRef-Proprietary
import { ko } from "../../packages/i18n/src/catalogs/ko";
import { expect, test } from "@playwright/test";
import { expectAccessible } from "../a11y";
import { go } from "../flows";
import { SETUP_DEPARTMENT, tenantInSetup } from "../setup-flows";
import { apiOf, bearerOf } from "../helpers/api";
import { confirmImportColumns, chooseWorkbook, payPeriod } from "../helpers/import";
import { plain, workbook } from "../helpers/import-layouts";
import { gridRow, queue, settled } from "../helpers/import-queue";

// A person is a name and a registration number; 입사일 can come later. A row without it comes in flagged, placed by its
// 부서, never blocking the apply or go-live, and the date is filled in afterwards.

type Employee = { id: string; hire_date?: string | null; org_unit_id?: string | null; workplace_id?: string | null };

test("a person without 입사일 comes in flagged and placed by 부서, and neither the apply nor go-live waits for the date", { tag: ["@hr"] }, async ({ browser }) => {
  test.setTimeout(240_000);
  const { admin } = await tenantInSetup(browser, "nohiredate", "입사상사", false, "입사 본점");
  const api = apiOf(admin, bearerOf(admin));
  await go(admin, "/people/import");
  await chooseWorkbook(admin, "인사기록.xlsx", await workbook([plain("본사", [
    { number: "ND-0001", name: "한입사", unit: SETUP_DEPARTMENT, position: "사원", hired: "2024-03-04" },
    { number: "ND-0002", name: "두미정", unit: SETUP_DEPARTMENT, position: "사원", hired: "" },
  ])]));
  await payPeriod(admin);
  await admin.getByRole("button", { name: "명부 미리보기" }).click();
  await confirmImportColumns(admin);
  await admin.getByRole("button", { name: "모의 반영 실행" }).click();
  await settled(admin);

  // The missing date is said, and it does not block.
  const flagged = await gridRow(queue(admin), ko["importReview.reason.missing_hire_date"]);
  await expect(flagged).not.toContainText(ko["importReview.blocking"]);
  await expectAccessible(admin, "import: a row without 입사일");
  const apply = admin.getByRole("button", { name: "명부 반영: 신규 2명 · 갱신 0명" });
  await expect(apply).toBeEnabled();
  await apply.click();
  await expect(admin.getByRole("heading", { name: "명부를 반영했습니다" })).toBeVisible({ timeout: 60_000 });

  const read = async (number: string) => ((await (await api(`/employees?employee_number=${number}`)).json()) as { items: Employee[] }).items[0]!;
  const undated = await read("ND-0002");
  expect(undated.hire_date ?? null).toBeNull();
  expect(undated.org_unit_id).toBeTruthy();
  expect(undated.workplace_id).toBeTruthy();

  // Go-live names nobody for the missing date.
  const preview = (await (await api("/onboarding/go-live/preview")).json()) as { blockers: { code: string; records: { id: string }[] }[] };
  expect(preview.blockers.filter((b) => b.records.some((r) => r.id === undated.id)).map((b) => b.code)).toEqual([]);
});

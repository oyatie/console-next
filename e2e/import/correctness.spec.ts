// SPDX-License-Identifier: LicenseRef-Proprietary
import { loadCatalog, t } from "@console/i18n";
import { expect, test } from "@playwright/test";
import { expectAccessible } from "../a11y";
import { go } from "../flows";
import { startOperations, tenantInSetup } from "../setup-flows";
import { confirmImportColumns, chooseWorkbook } from "../helpers/import";
import { workbook, withRrn } from "../helpers/import-layouts";
import { gridRow, openItem, panel, queue, rowsGrid, settled } from "../helpers/import-queue";
import { apiOf, bearerOf, codeOf, headcount } from "../helpers/api";
import { addDepartments } from "../structure-flows";

// Import correctness (BE-MIG W02 W03 W12; contract-mig.md) from an empty company, no pay period given: a 고용형태 the
// catalog does not know blocks the apply until answered (null = empty is an answer, then named on the button); a
// near-miss 부서 is offered as a candidate and bound only by the click; known labels are listed as matched; a phone
// never shows in the preview; a total row is no person. The server refuses the apply while the label is open. All of
// that is after go-live: during setup the same employment type is listed without holding the apply.

const HEAD = ["사번", "성명", "부서", "직위", "입사일", "고용형태", "휴대전화"];
const ROWS = [
  ["CR-01", "가나다", "생산 1팀", "사원", "2020-03-02", "상용직", "010-1234-5678"],
  ["CR-02", "라마바", "생산 1팀", "사원", "2021-04-01", "촉탁", "010-1234-0001"],
  ["CR-03", "사아자", "", "대리", "2019-01-02", "상용직", ""],
  ["합계", "", "", "", "", "", "3명"],
];
// The near-miss department and the unknown employment type, as the file spells them.
const [nearUnit, contract] = [ROWS[0]![2]!, ROWS[1]![5]!];

test.beforeAll(() => loadCatalog("ko"));

test("import correctness: an unknown 고용형태 blocks until answered, a near 부서 binds only on click, no phone shown, no 합계 person", { tag: ["@hr", "@negative"] }, async ({ browser }) => {
  test.setTimeout(240_000);
  const { admin } = await tenantInSetup(browser, "migco", "정확상사", false, "정확 본점");
  const api = apiOf(admin, bearerOf(admin));
  // The 부서 on the org chart (trunk's cs-chart; /setup/org redirects there).
  await go(admin, "/org");
  await addDepartments(admin, "정확 본점", ["생산1팀"]);
  const file = await workbook([{ name: "본사", lines: withRrn([HEAD, ...ROWS]) }]);

  // During setup nothing a person can fill in later holds the apply: the unknown type is listed, not blocking. Not applied here.
  await go(admin, "/people/import");
  await chooseWorkbook(admin, "roster.xlsx", file);
  await admin.getByRole("button", { name: t("import.preview") }).click();
  await confirmImportColumns(admin);
  await admin.getByRole("button", { name: t("import.dryRun") }).click();
  await expect(await gridRow(queue(admin), contract)).not.toContainText(t("importReview.blocking"));
  await expect(admin.getByRole("button", { name: t("import.apply", { insert: 3, update: 0 }) })).toBeEnabled();
  expect(await headcount(api)).toBe(0);

  // After go-live the same file is asked first.
  await startOperations(admin);
  await go(admin, "/people/import");
  await chooseWorkbook(admin, "roster.xlsx", file);
  // No pay period: the roster takes none (both or neither).
  const read = admin.waitForResponse((r) => r.request().method() === "POST" && r.url().endsWith("/employees/import/preview"));
  await admin.getByRole("button", { name: t("import.preview") }).click();
  const previewed = (await (await read).json()) as { run_id: string; sheets_needing_mapping: number };
  // A person confirmed this sheet on the first upload, its labels included: it is read at once, with nothing to confirm.
  expect(previewed.sheets_needing_mapping).toBe(0);
  const runId = previewed.run_id;
  // The phone column is read but never shown; its digits appear nowhere on the page.
  await expect(admin.getByRole("table", { name: "열", exact: true }).getByRole("row").filter({ hasText: "휴대전화" })).toBeVisible();
  await expect(admin.locator("main")).not.toContainText("1234-5678");
  const dryRun = admin.waitForResponse((r) => r.request().method() === "POST" && new URL(r.url()).pathname.endsWith("/dry-run"));
  await admin.getByRole("button", { name: t("import.dryRun") }).click();
  const digest = ((await (await dryRun).json()) as { dry_run_digest: string }).dry_run_digest;
  await settled(admin);

  // 상용직 is matched without asking, and said so (the form's own word would read exactly); 촉탁 is a question that blocks.
  await expect(await gridRow(queue(admin), "상용직")).toContainText("이름 같음 · 자동");
  await expect(await gridRow(queue(admin), contract)).toContainText(t("importReview.blocking"));
  await expect(admin.getByRole("button", { name: /^명부 반영/ })).toHaveAttribute("aria-disabled", "true");
  const early = await api(`/employees/import/${runId}/apply`, "POST", { dry_run_digest: digest });
  expect([early.status(), await codeOf(early)]).toEqual([422, "import_unresolved"]);
  expect(await headcount(api)).toBe(0);
  // The 합계 row is no person.
  await expect(rowsGrid(admin)).not.toContainText("합계");

  // The near-miss department binds nothing on its own: it is offered as a department to add, and the near candidate is
  // offered beside it, bound only when picked.
  await expect(admin.getByRole("region", { name: t("importReview.newUnits.title", { count: 1 }) })).toContainText(nearUnit);
  await openItem(admin, nearUnit);
  const near = panel(admin).getByRole("group", { name: /“생산 1팀”와 비슷한 이름/ });
  await expect(near.getByRole("button", { pressed: true })).toHaveCount(0);
  await expectAccessible(admin, "import: candidates and a blocking label");
  await near.getByRole("button", { name: /생산1팀/ }).click();
  await settled(admin);
  // Nobody stays unplaced: the row with no department is placed under the company's one workplace.
  await expect(admin.getByText(/미배치 \d+명/)).toHaveCount(0);

  // 촉탁 left empty is an answer: the apply opens and names the people coming in without a type.
  await openItem(admin, contract);
  await panel(admin).getByLabel(/촉탁에 해당하는 고용 형태/).selectOption({ label: "비워 둡니다" });
  await settled(admin);
  await expect(admin.getByText("고용형태 없이 1명")).toBeVisible();
  const apply = admin.getByRole("button", { name: t("import.apply", { insert: 3, update: 0 }) });
  await expect(apply).toBeEnabled();
  await apply.click();
  await expect(admin.getByRole("heading", { name: t("import.done.title") })).toBeVisible({ timeout: 60_000 });
  expect(await headcount(api)).toBe(3);
  const facets = await (await api("/employees/facets")).json() as { review: { home_branch_review_required: number } };
  expect(facets.review.home_branch_review_required).toBe(0);
  const unplaced = await (await api("/employees/import/unplaced")).json() as { count: number };
  expect(unplaced.count).toBe(0);
  await go(admin, "/people");
  await expect(admin.getByText(/지점 미지정|소속 지점/)).toHaveCount(0);
});

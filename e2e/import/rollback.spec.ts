// SPDX-License-Identifier: LicenseRef-Proprietary
import { execFileSync } from "node:child_process";
import { readDevSecrets } from "../../scripts/dev-secrets";
import { expect, test, type Page } from "@playwright/test";
import type { components } from "@console/api/schema";
import { OWN_ECHO_MS } from "../../apps/web/src/lib/freshness";
import { expectAccessible } from "../a11y";
import { confirmGrantNotice, grantAccess } from "../access-flows";
import { firstSignIn, go, option, registerEmployee, reloadAndWait, stepUp, takeCode, unique } from "../flows";
import { SETUP_DEPARTMENT, startOperations, tenantInSetup } from "../setup-flows";
import { apiOf, bearerOf, codeOf, headcount } from "../helpers/api";
import { confirmImportColumns, chooseWorkbook } from "../helpers/import";
import { workbook, withRrn } from "../helpers/import-layouts";
import { settled } from "../helpers/import-queue";
import { letGrantsAge } from "../second-person-fixture";
import { PORTS } from "../slot";
import { shot } from "../shots";
import { forgetResize } from "../stability";

test("J-ONB-19: the applied run opens with file, actor, time and stored counts from recent imports", { tag: ["@hr", "@negative"] }, async ({ browser }) => {
  test.setTimeout(240_000);
  const { admin } = await tenantInSetup(browser, "rollbackrecord", "되돌리기테스트", false, "테스트 본점");
  const api = apiOf(admin, bearerOf(admin));
  await go(admin, "/people/import");
  await chooseWorkbook(admin, "되돌리기명부.xlsx", await workbook([{ name: "명부", lines: withRrn([
    ["사번", "성명", "입사일", "고용형태"],
    ["RB-001", "가테스트", "2020-03-02", "정규직"],
    ["RB-002", "나테스트", "2021-04-01", "정규직"],
  ]) }]));
  await admin.getByRole("button", { name: "명부 미리보기" }).click();
  const confirmed = await confirmImportColumns(admin);
  expect(confirmed).toBeDefined();
  const run = confirmed!.run_id;
  await admin.getByRole("button", { name: "모의 반영 실행" }).click();
  await settled(admin);
  await admin.getByRole("button", { name: /^명부 반영: 신규 2명/ }).click();
  await expect(admin.getByRole("heading", { name: "명부를 반영했습니다" })).toBeVisible({ timeout: 60_000 });
  const done = admin.getByRole("region", { name: "명부를 반영했습니다" });
  await expect(done.getByRole("heading", { name: "되돌리기명부.xlsx" })).toBeVisible();
  await expect(done.locator("time")).toHaveAttribute("datetime", /T/);
  await expect(done.locator("time")).toContainText(/반영했습니다/);
  await expect(done).toContainText("신규 2명");
  await expectAccessible(admin, "import run record: file, actor, time, counts");

  await admin.getByRole("link", { name: "다른 명부 가져오기" }).click();
  const recent = admin.getByRole("region", { name: "최근 가져오기" });
  const link = recent.getByRole("link", { name: "되돌리기명부.xlsx" });
  await expect(link).toHaveAttribute("href", `/people/import?run=${run}`);
  await expectAccessible(admin, "import recent runs");
  await link.click();
  await expect(done.getByRole("heading", { name: "되돌리기명부.xlsx" })).toBeVisible();
  await expect(done).toContainText("신규 2명");
  const missing = await api(`/employee-import-runs/${crypto.randomUUID()}`);
  expect([missing.status(), await codeOf(missing)]).toEqual([404, "import_run_not_found"]);
  await expect(done).toContainText("신규 2명");
});

/** `confirmedBefore`: a person confirmed this sheet on an earlier file, its labels included, so it is read at once. */
async function applyRoster(page: Page, filename: string, lines: string[][], confirmedBefore = false) {
  await page.goto("/people/import");
  await chooseWorkbook(page, filename, await workbook([{ name: "명부", lines: withRrn(lines) }]));
  const read = page.waitForResponse((r) => r.request().method() === "POST" && r.url().endsWith("/employees/import/preview"));
  await page.getByRole("button", { name: "명부 미리보기" }).click();
  const previewed = (await (await read).json()) as { run_id: string; sheets_needing_mapping: number };
  expect(previewed.sheets_needing_mapping).toBe(confirmedBefore ? 0 : 1);
  const confirmed = confirmedBefore ? previewed : await confirmImportColumns(page);
  expect(confirmed).toBeDefined();
  const run = confirmed!.run_id;
  await page.getByRole("button", { name: "모의 반영 실행" }).click();
  await settled(page);
  await page.getByRole("button", { name: /^명부 반영: 신규/ }).click();
  await expect(page.getByRole("heading", { name: "명부를 반영했습니다" })).toBeVisible({ timeout: 60_000 });
  return run;
}

const rollbackPanel = (page: Page) => page.getByRole("region", { name: "되돌리기", exact: true });
const rosterHeader = ["사번", "성명", "입사일", "고용형태", "직위"];

// Policy is test configuration: there is no tenant settings editor yet. People, accounts, grants and requests use UI.
function routeRollbackPolicy(slug: string) {
  execFileSync("psql", ["-X", "--set", "ON_ERROR_STOP=1", "--set", `slug=${slug}`, "--dbname", "console_dev"], {
    env: { ...process.env, PGHOST: "127.0.0.1", PGPORT: String(PORTS.pg), PGUSER: "console_app", PGPASSWORD: readDevSecrets().postgresAppPassword },
    input: `BEGIN;
SELECT set_config('app.current_org', id::text, true) FROM organizations WHERE slug = :'slug';
INSERT INTO tenant_setting_overrides (org_id, key, value, set_by, reason_code)
 SELECT o.id, 'approval.policy.import_rollback', '"route"'::jsonb, u.id, 'TEST'
 FROM organizations o JOIN users u ON u.org_id = o.id
 WHERE o.slug = :'slug' AND 'SUPER_ADMIN' = ANY(u.roles);
COMMIT;`,
    stdio: ["pipe", "pipe", "pipe"],
  });
}

test("SETUP rollback acknowledges two new people and one form-record update, then restores the roster", { tag: ["@hr", "@negative"] }, async ({ browser }) => {
  test.setTimeout(300_000);
  const { admin } = await tenantInSetup(browser, "rollbacksetup", "되돌림상사", false, "본점");
  const api = apiOf(admin, bearerOf(admin));
  await registerEmployee(admin, { name: "기존직원", number: "RB-FORM", hired: "2020-03-02", unit: "본점", position: "사원" });
  const originalRecord = new URL(admin.url()).pathname;
  expect(await headcount(api)).toBe(1);
  const run = await applyRoster(admin, "설정되돌리기.xlsx", [rosterHeader,
    ["RB-FORM", "기존직원", "2020-03-02", "정규직", "대리"],
    ["RB-NEW1", "가신규", "2021-04-01", "정규직", "사원"],
    ["RB-NEW2", "나신규", "2022-04-01", "정규직", "사원"],
  ]);
  expect(await headcount(api)).toBe(3);
  const panel = rollbackPanel(admin);
  await expect(panel.getByRole("region", { name: "RB-FORM", exact: true })).toContainText(/대리.*사원/);
  const execute = panel.getByRole("button", { name: /^되돌리기(?: 실행)?$/, exact: true });
  await expect(execute).toBeDisabled();
  await expectAccessible(admin, "rollback SETUP inverse preview, light and dark");
  await panel.getByRole("checkbox").press("Space");
  await expect(execute).toBeEnabled();
  await expectAccessible(admin, "rollback SETUP acknowledged, light and dark");
  const accepted = admin.waitForResponse(r => r.request().method() === "POST" && new URL(r.url()).pathname.endsWith(`/employee-import-runs/${run}/rollback`));
  await execute.click();
  const response = await accepted;
  expect(response.status()).toBe(202);
  expect(response.request().headers()["prefer"]).toBe("respond-async");
  await expect(panel.getByRole("status")).toContainText(/되돌렸습니다/);
  await expectAccessible(admin, "rollback SETUP completed, light and dark");
  expect(await headcount(api)).toBe(1);
  await go(admin, originalRecord);
  await expect(admin.getByRole("heading", { name: "기존직원", level: 1 })).toBeVisible();
  await expect(admin.locator("#f-position")).toContainText("사원");
  await go(admin, "/people/import");
  const recent = admin.getByRole("region", { name: "최근 가져오기" });
  await expect(recent.getByRole("row").filter({ hasText: "설정되돌리기.xlsx" })).toContainText("되돌림");
  const record = recent.getByRole("link", { name: "설정되돌리기.xlsx" });
  await expect(record).toHaveAttribute("href", `/people/import?run=${run}`);
  await record.click();
  await expect(rollbackPanel(admin).getByRole("status")).toContainText(/되돌렸습니다/);
});

test("in setup a later correction goes back with the run and a stale plan writes nothing", { tag: ["@hr", "@negative"] }, async ({ browser }) => {
  test.setTimeout(300_000);
  const { admin } = await tenantInSetup(browser, "rollbackblocked", "차단상사", false, "본점");
  const api = apiOf(admin, bearerOf(admin));
  await registerEmployee(admin, { name: "수정직원", number: "RB-EDIT", hired: "2020-03-02", unit: "본점" });
  const record = new URL(admin.url()).pathname;
  await applyRoster(admin, "첫명부.xlsx", [[...rosterHeader, "종사 업무"],
    ["RB-EDIT", "수정직원", "2020-03-02", "정규직", "대리", "설비 관리"],
  ]);
  const run = await applyRoster(admin, "둘째명부.xlsx", [[...rosterHeader, "종사 업무"],
    ["RB-EDIT", "수정직원", "2020-03-02", "정규직", "과장", "품질 관리"],
    ["RB-BLOCKNEW", "차단신규", "2021-04-01", "정규직", "사원", "품질 관리"],
  ], true);
  await go(admin, record);
  await admin.getByRole("button", { name: "휴대전화 수정" }).click();
  const phone = admin.getByRole("textbox", { name: "휴대전화" });
  await phone.fill("010-1234-0002");
  await phone.press("Enter");
  await expect(admin.getByRole("status").filter({ hasText: "저장했습니다" })).toBeVisible();
  const unrelated = await (await api(`/employee-import-runs/${run}/rollback/preview`, "POST")).json() as { blockers: unknown[]; preview_digest: string };
  expect(unrelated.blockers, "a later correction of a field this run did not set is preserved").toEqual([]);
  const employee = await (await api(record.replace(/^\/people\//, "/employees/"))).json() as { employee: { id: string; updated_at: string } };
  const preview = (r: { request(): { method(): string }; url(): string }) =>
    r.request().method() === "POST" && new URL(r.url()).pathname === `/api/v1/employee-import-runs/${run}/rollback/preview`;
  const refreshed = admin.waitForResponse(preview);
  await go(admin, `/people/import?run=${run}`);
  expect((await refreshed).status()).toBe(200);
  const panel = rollbackPanel(admin);
  const execute = panel.getByRole("button", { name: /^되돌리기(?: 실행)?$/, exact: true });
  await panel.getByRole("checkbox").press("Space");
  await expect(execute).toBeEnabled();
  let navigations = 0;
  admin.on("request", r => { if (r.isNavigationRequest()) navigations += 1; });
  // A frame within OWN_ECHO_MS of this tab's own write is that write's echo (lib/live): the other session corrects after it.
  await admin.waitForTimeout(OWN_ECHO_MS);
  const replanned = admin.waitForResponse(preview, { timeout: 10_000 });
  const corrected = await api(`/employees/${employee.employee.id}`, "PATCH", {
    expected_updated_at: employee.employee.updated_at,
    changes: { job: "생산 관리" }, reason_code: "INPUT_ERROR",
  });
  expect(corrected.status()).toBe(200);
  // In setup the correction does not hold the rollback: the plan is read again and asks to be acknowledged anew.
  expect((await replanned).status()).toBe(200);
  await expect(panel.getByRole("table")).toHaveCount(0);
  await expect(panel.getByRole("checkbox")).not.toBeChecked();
  await expect(execute).toBeDisabled();
  expect(navigations).toBe(0);
  const forced = await api(`/employee-import-runs/${run}/rollback`, "POST", {
    preview_digest: unrelated.preview_digest, acknowledged: true,
  }, { "Idempotency-Key": crypto.randomUUID() });
  expect([forced.status(), await codeOf(forced)]).toEqual([409, "rows_changed_since_preview"]);
  expect(await headcount(api)).toBe(2);
  await panel.getByRole("checkbox").press("Space");
  await execute.click();
  await expect(panel.getByRole("status")).toContainText(/되돌렸습니다/);
  expect(await headcount(api)).toBe(1);
  const after = await (await api(`/employees/${employee.employee.id}`)).json() as { employee: { job: string | null } };
  expect(after.employee.job, "the later correction went back with the run").toBe("설비 관리");
});

test("OPERATING rollback waits for another holder and reaches done through the live import frame", { tag: ["@hr", "@negative"] }, async ({ browser }) => {
  test.setTimeout(8 * 60_000);
  const slug = "rollbackroute";
  const { admin } = await tenantInSetup(browser, slug, "결정상사", false, "본점", "none");
  const api = apiOf(admin, bearerOf(admin));
  // Invite from the employee record so the reviewer is linked before receiving authority.
  await registerEmployee(admin, { name: "김검토", number: "RB-HOLDER", hired: "2020-03-02", unit: SETUP_DEPARTMENT });
  await admin.getByRole("button", { name: "계정 초대", exact: true }).click();
  await stepUp(admin.getByRole("dialog", { name: "계정 초대" }), "패스키로 확인하고 계정 초대", admin.getByLabel("일회용 코드"));
  const exec = await firstSignIn(browser, await takeCode(admin));
  await startOperations(admin);
  await grantAccess(admin, "김검토", "full");
  await reloadAndWait(exec);
  await confirmGrantNotice(exec, "full");
  letGrantsAge(unique(slug), "김검토");
  routeRollbackPolicy(unique(slug));
  const run = await applyRoster(admin, "결정명부.xlsx", [rosterHeader,
    ["RB-ROUTE", "결정직원", "2020-03-02", "정규직", "사원"],
  ]);
  const preview = await api(`/employee-import-runs/${run}/rollback/preview`, "POST");
  expect(preview.status()).toBe(200);
  expect((await preview.json() as { basis: string }).basis).toBe("SECOND_PERSON");
  const panel = rollbackPanel(admin);
  await option(admin, "되돌리는 이유", "다른 파일을 올림").click();
  await panel.getByRole("checkbox").press("Space");
  const requested = admin.waitForResponse(r => r.request().method() === "POST" && new URL(r.url()).pathname === `/api/v1/employee-import-runs/${run}/rollback`);
  await panel.getByRole("button", { name: "되돌리기 요청", exact: true }).click();
  const response = await requested;
  expect(response.status()).toBe(202);
  const outcome = await response.json() as { request_id: string };
  await expect(panel.getByRole("status")).toContainText(/다른.*승인/);
  await expect(panel.getByRole("button", { name: /승인|요청 반영/ })).toHaveCount(0);
  await expectAccessible(admin, "rollback pending for requester, light and dark");
  const self = await api(`/change-requests/${outcome.request_id}/decide`, "POST", {
    decision: "APPLY", reason_code: "REVIEWED",
  });
  expect([self.status(), await codeOf(self)]).toEqual([403, "authz_sod_requester"]);
  expect(await headcount(api)).toBe(2);
  const reviewerApi = apiOf(exec, bearerOf(exec));
  await go(exec, "/people/requests?sel=" + outcome.request_id);
  const inbox = await reviewerApi("/me/action-inbox?filter=turn");
  expect(inbox.status()).toBe(200);
  const pending = (await inbox.json() as components["schemas"]["ActionInboxResponse"])
    .items.find(item => item.id === `hr_request:${outcome.request_id}`);
  expect(pending).toMatchObject({ version: expect.any(String), policy: {
    key: "approval.policy.import_rollback", routed: true,
    merge_consecutive: false, bulk_allowed: false, step_up: false,
  } });
  const request = exec.getByRole("complementary", { name: "요청 상세" });
  await expect(request).toContainText("되돌리기");
  await request.getByRole("button", { name: "반영", exact: true }).click();
  await request.getByRole("textbox", { name: /^처리 사유/ }).fill("업로드 파일 확인");
  await expectAccessible(exec, "rollback request second holder decision, light and dark");
  let navigations = 0;
  admin.on("request", r => { if (r.isNavigationRequest()) navigations += 1; });
  await request.getByRole("button", { name: "요청 반영", exact: true }).click();
  await expect(panel.getByRole("status")).toContainText(/되돌렸습니다/);
  expect(navigations).toBe(0);
  await expect(admin).toHaveURL(new RegExp(`/people/import\\?run=${run}$`));
  await expectAccessible(admin, "rollback approved live without reload, light and dark");
  expect(await headcount(api)).toBe(1);
});

test("a clean twelve-row 사업장 import has no 지점 미지정 chips and its rollback restores the roster", { tag: ["@hr", "@negative"] }, async ({ browser }) => {
  test.setTimeout(300_000);
  const { admin } = await tenantInSetup(browser, "rollbackbranch", "지점가져오기", false, "본점");
  const api = apiOf(admin, bearerOf(admin));
  const before = (await headcount(api)) ?? 0;
  const run = await applyRoster(admin, "지점명부.xlsx", [
    [...rosterHeader, "사업장"],
    ...Array.from({ length: 12 }, (_, n) => [`BR-${n + 1}`, `지점직원${n + 1}`, "2020-03-02", "정규직", "사원", "본점"]),
  ]);
  expect(await headcount(api)).toBe(before + 12);
  await go(admin, "/people");
  await expect(admin.getByText("지점직원1", { exact: true })).toBeVisible();
  const directory = await api("/employees?limit=100");
  expect(directory.status()).toBe(200);
  const { items } = await directory.json() as components["schemas"]["EmployeePage"];
  const imported = items.filter(e => /^BR-\d+$/.test(e.employee_number ?? ""));
  expect(imported).toHaveLength(12);
  expect(imported.map(e => e.home_branch_name)).toEqual(Array(12).fill("본점"));
  for (const width of [1440, 390]) {
    await admin.setViewportSize({ width, height: 960 });
    await forgetResize(admin);
    for (const theme of ["light", "dark"] as const) {
      await admin.locator("html").evaluate((el, value) => { el.dataset.theme = value; }, theme);
      await expect(admin.getByText("지점 미지정", { exact: true })).toHaveCount(0);
      await expectAccessible(admin, `imported home branches ${width} ${theme}`);
      await shot(admin, `people--import-home-branch--${width}-${theme}`);
    }
  }
  await admin.setViewportSize({ width: 1440, height: 960 });
  await admin.locator("html").evaluate(el => { el.dataset.theme = "light"; });
  await go(admin, `/people/import?run=${run}`);
  const panel = rollbackPanel(admin);
  await panel.getByRole("checkbox").press("Space");
  await panel.getByRole("button", { name: /^되돌리기(?: 실행)?$/, exact: true }).click();
  await expect(panel.getByRole("status")).toContainText(/되돌렸습니다/);
  expect(await headcount(api)).toBe(before);
  await go(admin, "/people/import");
  await expect(admin.getByRole("region", { name: "최근 가져오기" }).getByRole("row").filter({ hasText: "지점명부.xlsx" })).toContainText("되돌림");
});

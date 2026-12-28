// SPDX-License-Identifier: LicenseRef-Proprietary
import { ko } from "../packages/i18n/src/catalogs/ko";
import { bootKo } from "../packages/i18n/src/catalogs/boot";
import { shell } from "./shell";
import { expect, test } from "@playwright/test";
import { expectAccessible } from "./a11y";
import { authenticatorOf, virtualAuthenticator } from "./auth";
import { apiAs, soloTenant } from "./chaos";
import { inviteAccount } from "./access-flows";
import { chooseRadio, go, kstDate, routeReady, gotoAndWait, reloadAndWait } from "./flows";
import { openStep, setupCompany, setupRail } from "./setup-flows";
import { addDepartments } from "./structure-flows";
import { confirmImportColumns, chooseWorkbook } from "./helpers/import";
import { many, plain, rrnFor, workbook } from "./helpers/import-layouts";
import { grantSetupRole, probeActions } from "./helpers/first-run";
import { rowsGrid } from "./helpers/import-queue";

test("setup actions fit inside the inbox rail at 390px", { tag: ["@first-run", "@regression"] }, async ({ browser }) => {
  const admin = await soloTenant(browser, "inbox-rail-narrow", "설정화면그룹");
  await admin.setViewportSize({ width: 390, height: 844 });
  await gotoAndWait(admin, "/");
  const rail = setupRail(admin);
  // A phone card keeps the step's one action inside it; the step's other ways open with the step, in reach.
  const step = rail.locator("[data-step]").first();
  await expect(step).toBeVisible();
  await expect(step.getByRole("link")).toHaveCount(1);
  const bounds = await step.boundingBox();
  expect(bounds).not.toBeNull();
  for (const link of await step.getByRole("link").all()) {
    const action = await link.boundingBox();
    expect(action).not.toBeNull();
    expect(action!.x).toBeGreaterThanOrEqual(bounds!.x);
    expect(action!.x + action!.width).toBeLessThanOrEqual(bounds!.x + bounds!.width);
  }
  await expectAccessible(admin, "setup rail inside the narrow inbox");
  const pane = await openStep(admin, "entity");
  await expect(pane.getByRole("link")).toHaveCount(3);
  for (const link of await pane.getByRole("link").all()) {
    const action = await link.boundingBox();
    expect(action!.x).toBeGreaterThanOrEqual(0);
    expect(action!.x + action!.width).toBeLessThanOrEqual(390);
  }
  await admin.context().close();
});

test("BL-013: solo rail, equal paths, J/K, 2,000 applied people and a prepared role", { tag: ["@first-run", "@hr"] }, async ({ browser }, info) => {
  test.setTimeout(300_000);
  const admin = await soloTenant(browser, "ideal-rail", "첫운영그룹");
  const read = apiAs(admin);
  await reloadAndWait(admin);
  const rail = setupRail(admin);
  const steps = rail.locator("[data-step]");
  await expect(steps).toHaveCount(8);
  const checklist = await read<{ steps: { key: string }[] }>("/api/v1/onboarding/checklist");
  expect(checklist.steps.map((s) => s.key)).toEqual(["entity", "workplace", "org", "passkey", "employees", "roles", "overtime", "golive"]);
  const entity = steps.first();
  // The legal entity can wait, so the one primary is on the first step that cannot: the viewer's passkey.
  await expect(rail.locator('[aria-current="step"]').getByRole("button", { name: ko["account.passkey.add"], exact: true })).toHaveClass("btn btn--primary btn--sm");
  expect(await entity.getByRole("link").evaluateAll((els) => els.map((el) => el.className))).toEqual(["btn btn--sm"]);
  // Its pane beside it carries the two equal paths and never repeats the row's action.
  const pane = await openStep(admin, "entity");
  expect(await pane.getByRole("link").evaluateAll((els) => els.map((el) => el.className))).toEqual(["btn btn--sm", "btn btn--sm"]);
  await entity.focus();
  await admin.keyboard.press("j");
  await expect(steps.nth(1)).toBeFocused();
  await admin.keyboard.press("k");
  await expect(entity).toBeFocused();
  await admin.keyboard.press("Tab");
  await expect(entity.getByRole("link")).toBeFocused();
  await admin.keyboard.press("Enter");
  await expect(admin).toHaveURL(/\/org\/entities\/new$/);
  await go(admin, "/");
  await expectAccessible(admin, "ideal first-run empty rail");
  await probeActions(admin);
  await setupCompany(admin, "첫운영정밀", "본사");
  await go(admin, "/org");
  await addDepartments(admin, "본사", ["인사팀"]);
  await go(admin, "/");
  await admin.route("**/api/v1/auth/passkey/register/start", async (route) => {
    await authenticatorOf(admin).remove();
    await virtualAuthenticator(admin);
    await route.continue();
  }, { times: 1 });
  await rail.locator('[aria-current="step"]').getByRole("button", { name: ko["account.passkey.add"], exact: true }).click();
  // The viewer's own passkey moves the open step on to employees, whose pane holds its ways in.
  const employees = steps.filter({ hasText: "직원 등록" });
  await expect(employees).toHaveAttribute("aria-current", "step");
  await expect(pane.getByRole("link", { name: ko["importEntry.open"], exact: true })).toHaveAttribute("href", "/people/import?mode=sheet");
  await expect(pane.getByRole("button", { name: ko["import.form.download"], exact: true })).toBeVisible();
  await expect(pane.getByRole("link", { name: "명부 가져오기", exact: true })).toBeVisible();
  const rows = many("FR", 2000, ["인사팀"]).map((r, i) => ({ ...r, name: `직원${String(i + 1).padStart(4, "0")}`, hired: kstDate(-30), unit: i < 1982 ? "인사팀" : "" }));
  await pane.getByRole("link", { name: "명부 가져오기", exact: true }).click();
  await chooseWorkbook(admin, "2000명.xlsx", await workbook([plain("첫운영정밀", rows)]));
  await admin.getByRole("button", { name: "명부 미리보기" }).click();
  await confirmImportColumns(admin);
  await admin.getByRole("button", { name: "모의 반영 실행" }).click();
  await expect(rowsGrid(admin)).toBeVisible({ timeout: 60_000 });
  await admin.getByRole("button", { name: "명부 반영: 신규 2,000명 · 갱신 0명" }).click();
  await expect(admin.getByRole("heading", { name: "명부를 반영했습니다" })).toBeVisible({ timeout: 120_000 });
  const refreshed = admin.waitForResponse((r) => r.request().method() === "GET" && new URL(r.url()).pathname === "/api/v1/me/action-inbox");
  // By the rail's link, as a user goes: the rail reveals readiness the apply turned (attendance, once people exist) on the
  // next navigation, which a user makes by clicking; go() navigates with no input, so that reveal would read as a shift.
  await shell(admin).navigation.getByRole("link", { name: new RegExp(`^${bootKo["shell.link.todo"]}`) }).click();
  await routeReady(admin, "/");
  expect((await refreshed).status()).toBe(200);
  // The one legal entity's one workplace takes the 18 rows naming no department: placed, and the rail asks for their
  // departments.
  await expect(rail).toContainText(ko["setup.remedy.assign_department"].replace("{count, number}", "18"));
  await expect(rail).not.toContainText(ko["setup.stats.unplacedCount"].replace(" {count, number}", ""));
  await expect(employees).not.toHaveAttribute("aria-current", "step");
  const counts = await read<{ summary: { people: number; placed: number; unplaced: number } }>("/api/v1/onboarding/checklist");
  expect(counts.summary).toMatchObject({ people: 2000, placed: 2000, unplaced: 0 });
  for (const name of ["조직 시트 내려받기", "설정 단계 기록"]) await expect(admin.getByRole("main").getByText(name, { exact: true }).last()).toBeVisible();
  await inviteAccount(admin, "테스트 사용자", "none");
  await grantSetupRole(admin, "테스트 사용자", "명부 관리", true);
  await go(admin, "/");
  const roles = steps.filter({ hasText: "역할 · 담당자 초대" });
  await expect(roles).toHaveAttribute("data-state", "done");
  await expectAccessible(admin, "ideal rail 2000 people prepared role");
  await probeActions(admin);
  await admin.screenshot({ path: info.outputPath("rail-2000.png"), fullPage: true });
  await go(admin, "/setup/go-live");
  const breakdown = admin.getByRole("table", { name: "법인 · 사업장별 인원" });
  await expect(breakdown).toContainText("2,000");
  await expect(breakdown.getByRole("row").filter({ hasText: "사업장 · 본사" }).getByRole("cell").nth(2)).toHaveText("2"); // 본사 and the setup 부서
  await expect(admin.getByRole("table", { name: "운영 시작부터 적용되는 역할" })).toContainText("테스트 사용자");
  await expect(admin.getByRole("main")).toContainText("준비된 권한 1건");
});

test("BL-013 bulk paths keep legal facts and lock a pending employee paste read", { tag: ["@first-run", "@regression"] }, async ({ browser }) => {
  const admin = await soloTenant(browser, "ideal-paste", "목록그룹");
  await (await openStep(admin, "entity")).getByRole("link", { name: "목록 붙여넣기" }).click();
  await admin.getByRole("textbox", { name: "법인 목록" }).fill("법인 이름\t종류\t대표자\t대표 방식\n목록개인\tINDIVIDUAL\t김대표\tJOINT");
  await admin.getByRole("button", { name: "열 연결", exact: true }).click();
  await admin.getByRole("button", { name: "입력값 확인" }).click();
  const preview = admin.getByRole("button", { name: "등록 미리보기" });
  await expect(preview).toHaveAttribute("aria-disabled", "true");
  const mode = admin.getByRole("radiogroup", { name: /^대표 방식/ });
  await chooseRadio(mode, /^단독대표$/);
  await preview.click();
  await admin.getByRole("button", { name: "기록 1건 반영" }).click();
  await expect(admin.getByRole("status").filter({ hasText: "기록 1건을 반영했습니다" }).first()).toBeVisible();
  await probeActions(admin);
  await go(admin, "/people/import?mode=paste");
  // A person is a name and a registration number: the pasted list carries one (made up, with a valid check digit).
  await admin.getByRole("textbox", { name: "직원 목록" }).fill(`성명\t사번\t입사일\t주민등록번호\n목록직원\tP-1\t2025-01-01\t${rrnFor("ideal-paste:P-1")}`);
  let release!: () => void;
  const gate = new Promise<void>((ok) => { release = ok; });
  await admin.route("**/api/v1/employees/import/preview", async (r) => { await gate; await r.continue(); });
  // The source must stay bound to the in-flight preview even if someone tries to edit it.
  await admin.getByRole("button", { name: "명부 미리보기" }).click();
  await expect(admin.getByRole("textbox", { name: "직원 목록" })).toBeDisabled();
  release();
  await expect(admin.getByRole("button", { name: "모의 반영 실행" })).toBeVisible({ timeout: 30_000 });
  await confirmImportColumns(admin);
  await admin.getByRole("button", { name: "모의 반영 실행" }).click();
  const applied = admin.waitForResponse((r) => r.request().method() === "POST" && /\/employees\/import\/[^/]+\/apply$/.test(r.url()));
  await admin.getByRole("button", { name: "명부 반영: 신규 1명 · 갱신 0명" }).click();
  expect([200, 202]).toContain((await applied).status());
  await expect(admin.getByRole("heading", { name: "명부를 반영했습니다" })).toBeVisible();
});

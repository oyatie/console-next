// SPDX-License-Identifier: LicenseRef-Proprietary
import { inlineUnitDetails } from "../structure-flows";
import { inviteAccount } from "../access-flows";
import { expect, type Browser, type Page, type PlaywrightTestOptions } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { commitLabel } from "../../apps/web/src/ui/composer/actions";
import { bizRegNoChecksumOk, corpRegNoChecksumOk } from "../../apps/web/src/lib/pure/formats";
import { chooseRadio, firstSignIn, go, kstDate, routeReady, stepUp, takeCode } from "../flows";
import { apiOf, bearerOf, headcount } from "../helpers/api";
import { firstWorkplace } from "../helpers/entity";
import { confirmImportColumns, chooseWorkbook, payPeriod } from "../helpers/import";
import { many, plain, workbook } from "../helpers/import-layouts";
import { panel, quickWorkplace } from "../helpers/structure";
import { openTenant } from "../helpers/tenant";
import { REGISTRATION_FIXTURES, registerEntity, SETUP_DEPARTMENT, setupCompany, startOperations } from "../setup-flows";
import { fillDate, reasonBox, signOff, todayPreset } from "../sheet";
import { reasonChip } from "../helpers/lifecycle";
import { hrAct } from "../record";
import { seededExperience } from "../experience";
import { budget } from "./budget";

/** Keep the unallocated prefix and use the product's checksum validators for additional fictional corporations. */
export function registration(index: number) {
  const next = (seed: string, valid: (value: string) => boolean) => {
    const body = String(Number(seed.slice(0, -1)) + index).padStart(seed.length - 1, "0");
    const digit = Array.from({ length: 10 }, (_, n) => n).find(n => valid(body + n));
    expect(body.startsWith("000") && digit !== undefined).toBe(true);
    return body + digit;
  };
  return { brn: next(REGISTRATION_FIXTURES.primary.brn, bizRegNoChecksumOk), crn: next(REGISTRATION_FIXTURES.primary.crn, corpRegNoChecksumOk) };
}

type Seed = PlaywrightTestOptions["storageState"];
/** The record journey drives Console's inline pay group setup; under another style it stops here with that reason, not on a locator timeout. */
const consoleOnly = (storageState: Seed) =>
  expect(seededExperience(storageState), "the record journey sets its pay group up inline, as Console draws it; Classic uses a sheet").toBe("console");

/** Records use product controls. GET probes verify the saved shape and supply concrete route ids. */
export async function buildTenant(browser: Browser, storageState: Seed) {
  consoleOnly(storageState);
  const admin = await openTenant(browser, "route-load", "가상성능그룹");
  admin.setDefaultTimeout(300_000);
  await admin.setViewportSize({ width: 1440, height: 900 });
  const token = bearerOf(admin), api = apiOf(admin, token);
  const companies = Array.from({ length: budget.shape.entities }, (_, i) => `가상성능법인${i + 1}`);
  const places = Array.from({ length: budget.shape.workplaces }, (_, i) => `가상사업장${i + 1}`);
  const depts = Array.from({ length: budget.shape.departments }, (_, i) => i === 0 ? SETUP_DEPARTMENT : `가상부서${i + 1}`);
  await setupCompany(admin, companies[0]!, places[0]!);
  for (const [i, company] of companies.entries()) {
    if (i > 0) {
      await go(admin, "/org/entities/new");
      await registerEntity(admin, company, false, undefined, registration(i));
      await firstWorkplace(admin, company, places[i * places.length / companies.length]!);
    }
    for (let at = i * places.length / companies.length; at < (i + 1) * places.length / companies.length; at++) {
      const place = places[at]!;
      if (at % (places.length / companies.length) !== 0) {
        await quickWorkplace(admin, new RegExp(`주식회사 ${company}(?:\\s|$)`), place, { road: "서울특별시 강남구 테헤란로 152", zip: "06236" });
      }
    }
    const units = depts.filter((_, n) => Math.floor((n % places.length) / (places.length / companies.length)) === i);
    await go(admin, "/org/import");
    const chooser = admin.waitForEvent("filechooser");
    await admin.getByRole("button", { name: "파일 선택" }).click();
    const departments = depts.flatMap((name, n) => n !== 0 && units.includes(name) ? [[`주식회사 ${company}`, places[n % places.length]!, name]] : []);
    await (await chooser).setFiles({ name: "가상조직.xlsx", mimeType: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", buffer: await workbook([{ name: "부서", lines: [["회사", "사업장", "부서"], ...departments] }]) });
    await expect(admin.getByLabel("사업장 열")).toHaveValue("workplace");
    await admin.getByRole("button", { name: "다음: 값 연결" }).click();
    await admin.locator("#values-head").waitFor();
    const pickName = new RegExp(`^주식회사 ${company} · 어디에`);
    const companySelect = admin.getByRole("combobox", { name: pickName });
    if (await companySelect.count()) await companySelect.selectOption({ label: `주식회사 ${company}` });
    else await admin.getByRole("radiogroup", { name: pickName }).getByText(`주식회사 ${company}`, { exact: true }).click();
    await admin.getByRole("button", { name: "다음: 미리보기" }).click();
    const applied = admin.waitForResponse(r => r.request().method() === "POST" && new URL(r.url()).pathname === "/api/v1/org-structure/batches");
    await admin.getByRole("button", { name: `${departments.length}건 적용`, exact: true }).click();
    expect((await applied).status()).toBe(201);
    const rows = many(`000-${i + 1}`, budget.shape.employees / companies.length, units);
    for (let at = 0; at < rows.length; at += 200) {
      if (at === 0) await go(admin, "/people/import");
      else await admin.getByRole("link", { name: "다른 명부 가져오기", exact: true }).click();
      await chooseWorkbook(admin, `가상명부_${i + 1}_${at}.xlsx`, await workbook([plain(company, rows.slice(at, at + 200))]));
      await payPeriod(admin);
      await admin.getByRole("button", { name: "명부 미리보기" }).click();
      await confirmImportColumns(admin);
      await admin.getByRole("button", { name: "모의 반영 실행" }).click();
      const applied = admin.waitForResponse(r => r.request().method() === "POST" && /\/employees\/import\/[^/]+\/apply$/.test(new URL(r.url()).pathname));
      await admin.getByRole("button", { name: "명부 반영: 신규 200명 · 갱신 0명" }).click();
      const response = await applied;
      expect([200, 202]).toContain(response.status());
      const done = admin.getByRole("heading", { name: "명부를 반영했습니다" });
      const run = new URL(response.url()).pathname.split("/").at(-2);
      // Reload only once the screen has taken the answer: the result or the job's progress puts the run in the address,
      // so a reload reads it from the server. A reload before that lands on a fresh upload, which no longer follows it.
      await expect(done.or(admin.getByRole("heading", { name: "명부 반영 중" }))).toBeVisible();
      await expect(admin).toHaveURL(url => url.searchParams.get("run") === run);
      // Resume the active job when a delayed event-stream frame leaves the progress view behind.
      await expect(async () => {
        if (await done.isVisible()) return;
        await admin.reload();
        await expect(done).toBeVisible({ timeout: 10_000 });
      }).toPass({ timeout: 300_000, intervals: [5000] });
      await expect(admin.getByText("신규 200명 · 갱신 0명 · 건너뜀 0명")).toBeVisible();
    }
    console.log(`Synthetic tenant: ${i + 1}/${companies.length} entities and ${(i + 1) * rows.length} employees created through the UI`);
  }
  await startOperations(admin);
  expect(await headcount(api)).toBe(budget.shape.employees);
  const get = async (path: string) => {
    const response = await api(path);
    expect(response.status(), path).toBe(200);
    return response.json();
  };
  const entities = (await get("/legal-entities")).items as { id: string }[];
  const workplaces = (await get("/workplaces")).items as { id: string }[];
  const units = (await get("/org-units")).items as { id: string; name: string; kind: string }[];
  expect(entities).toHaveLength(budget.shape.entities);
  expect(workplaces).toHaveLength(budget.shape.workplaces);
  expect(units.filter(u => u.kind === "DEPARTMENT")).toHaveLength(budget.shape.departments);
  const person = (await get("/employees?limit=1&search=000-1-0001")).items[0] as { id: string };
  const me = await get("/users/me") as { id: string };
  // The lifecycle engine registers a document when its first governed hold is recorded.
  const lifecycleId = crypto.randomUUID();
  const hold = await api(`/lifecycles/document/${lifecycleId}/hold`, "POST", { legalHold: true }, { "Idempotency-Key": crypto.randomUUID() });
  expect(hold.status()).toBe(200);
  const urls: Record<string, string> = {
    "/audit/lifecycles/$objectType/$objectId": `/audit/lifecycles/document/${lifecycleId}`,
    "/org/entities/$id": `/org/entities/${entities[0]!.id}`,
    "/org/entities/$id/workplaces/new": `/org/entities/${entities[0]!.id}/workplaces/new`,
    "/people/$id": `/people/${person.id}`,
    "/people/$id/identifiers": `/people/${person.id}/identifiers`,
    "/access/people/$accountId": `/access/people/${me.id}`,
  };
  const reviewer = await recordRoutes(admin, urls, depts, units.find(u => u.name === depts.at(-1))!.id, storageState);
  const colleague = await moduleRecords(admin, urls);
  expect(await headcount(api)).toBe(budget.shape.employees);
  return { admin, urls, colleague, reviewer };
}

/** Routes a tenant-made grant reaches and the ops account never holds, so a granted colleague measures them. */
export const colleagueRoutes: readonly string[] = [];
/** Routes served only to an account an evaluation names; none are mounted in the core web build. */
export const reviewerRoutes: readonly string[] = [];

/** Seeds governed records required by dynamic core routes during load measurement. */
export async function moduleRecords(admin: Page, urls: Record<string, string>) {
  const token = bearerOf(admin), api = apiOf(admin, token);
  await admin.reload();
  await expect.poll(token).not.toBe("");
  const created = async (path: string, body: object, as = api) => {
    const response = await as(path, "POST", body, { "Idempotency-Key": crypto.randomUUID() });
    expect(response.status(), `${path} ${await response.text()}`).toBe(201);
    return await response.json() as { id: string };
  };
  // A draft key is dotted lower-case segments.
  urls["/access/policies/$draftId"] = `/access/policies/${(await created("/policy/drafts", { draft_key: "perf.route_load", title: "Synthetic perf policy", blocks: { effect: "permit", action: "view", resource_type: "work_order", conditions: [] } })).id}`;
  const colleague = await firstSignIn(admin.context().browser()!, await inviteAccount(admin, "Perf Colleague", "full"));
  await colleague.reload();
  return colleague;
}

export async function recordRoutes(admin: Page, urls: Record<string, string>, depts: string[], departmentId: string, storageState: Seed) {
  consoleOnly(storageState);
  await loadCatalog("ko");
  const api = apiOf(admin, bearerOf(admin));
  await go(admin, "/access/roles/new");
  await admin.getByRole("textbox", { name: /^역할 이름/ }).fill("가상 조회 역할");
  await admin.getByRole("checkbox", { name: "인사기본 조회" }).click();
  const role = admin.waitForResponse(r => r.request().method() === "POST" && new URL(r.url()).pathname === "/api/v1/access/roles");
  await admin.getByRole("button", { name: "역할 추가" }).click();
  expect((await role).status()).toBe(201);
  urls["/access/roles/$roleId"] = `/access/roles/${(await (await role).json()).id as string}`;
  // The editor returns to the role list once the save's reads re-land; a navigation before that is overridden.
  await admin.waitForURL(url => url.pathname === "/access/roles");
  await routeReady(admin, "/access/roles");

  await go(admin, urls["/people/$id"]!);
  await hrAct(admin, "전보");
  const transfer = admin.getByRole("dialog", { name: /전보/ });
  await transfer.getByRole("combobox", { name: "어디로" }).fill(depts[budget.shape.workplaces]!);
  await admin.getByRole("option", { name: new RegExp(`${depts[budget.shape.workplaces]!}(?:\\s|$)`) }).click();
  await fillDate(transfer, kstDate(7));
  await reasonChip(transfer, "조직 개편").click();
  await reasonBox(transfer).fill("가상 성능 측정용 발령");
  await signOff(transfer);
  const event = admin.waitForRequest(r => r.method() === "POST" && /\/lifecycle-events$/.test(new URL(r.url()).pathname));
  await transfer.getByRole("button", { name: /^전보 1명 예약/ }).click();
  urls["/requests/$id"] = `/requests/${(await event).headers()["idempotency-key"]!}`;
  await expect(transfer).toBeHidden();
  await go(admin, "/people/notices/new");
  await admin.getByRole("checkbox", { name: /전보/ }).first().check();
  await todayPreset(admin).click();
  await admin.getByRole("button", { name: /^공고 작성/ }).click();
  await admin.waitForURL(/\/people\/notices\/[0-9a-f-]+$/);
  urls["/people/notices/$noticeId"] = new URL(admin.url()).pathname;

  await go(admin, urls["/people/$id"]!);
  await admin.getByRole("button", { name: "퇴직 보고" }).press("Enter");
  const exit = admin.getByRole("dialog", { name: /퇴직 보고/ });
  await fillDate(exit, kstDate(30), "마지막 근무일");
  await exit.getByLabel("퇴직 경위").fill("가상 퇴직 예정");
  await exit.getByRole("radiogroup", { name: /^퇴직 사유/ }).getByText("개인 사정", { exact: true }).click();
  const reported = admin.waitForResponse(r => r.request().method() === "POST" && new URL(r.url()).pathname === "/api/v1/hr/exit-cases");
  await exit.getByRole("button", { name: "퇴직 보고 1명 적용" }).click();
  expect((await reported).status()).toBe(201);
  urls["/people/exits/$id"] = `/people/exits/${(await (await reported).json()).id as string}`;
  await expect(exit).toBeHidden();

  await go(admin, "/people/certificates");
  await admin.getByRole("button", { name: "번호·직인 설정" }).click();
  await chooseRadio(admin.getByRole("dialog"), /주식회사 가상성능법인1/);
  await admin.getByLabel(/^번호 접두어/).fill("LAB");
  await admin.getByLabel(/^일련번호 자릿수/).fill("6");
  await admin.getByLabel(/^직인 표기/).fill("가상성능법인 대표이사");
  const saved = admin.waitForResponse((r) => r.url().endsWith("/api/v1/hr/certificate-settings") && r.request().method() === "PUT");
  await admin.getByRole("dialog").getByRole("button", { name: "저장", exact: true }).click();
  expect((await saved).status()).toBe(200);
  await expect(admin.getByRole("dialog")).toBeHidden();
  await go(admin, urls["/people/$id"]!);
  await admin.getByRole("button", { name: "증명서", exact: true }).press("Enter");
  const certificate = admin.getByRole("dialog", { name: "증명서 발급" });
  await chooseRadio(certificate, /재직증명서/);
  await certificate.getByRole("checkbox", { name: "사용 기간" }).locator("xpath=ancestor::label[1]").click();
  await certificate.getByLabel(/^제출 목적/).fill("가상 성능 측정");
  await certificate.getByRole("button", { name: "발급", exact: true }).click();
  await admin.waitForURL(/\/people\/certificates\/[0-9a-f-]+$/);
  urls["/people/certificates/$certificateId"] = new URL(admin.url()).pathname;

  // shortcut: no approval-policy editor exists; use its governed API until the editor ships.
  const policy = await api("/settings/approval.policy.org_structure", "POST", { value: "route", reason_code: "POLICY_REVIEW" });
  expect(policy.status()).toBe(201);
  await admin.reload();
  await go(admin, `/org?sel=${departmentId}`);
  const selected = panel(admin, depts.at(-1)!);
  await expect(selected).toBeVisible();
  await selected.getByRole("button", { name: "부서 이름 수정", exact: true }).click();
  const renameInput = selected.getByRole("textbox", { name: new RegExp(`^${depts.at(-1)!}의 새 이름`) });
  await renameInput.fill("가상미래부서");
  await inlineUnitDetails(admin, selected, kstDate(14));
  const change = admin.waitForResponse(r => r.request().method() === "POST" && /\/org-changes\/[^/]+\/submit$/.test(new URL(r.url()).pathname));
  await selected.getByRole("button", { name: "이름 변경", exact: true }).click();
  expect((await change).status()).toBe(200);
  urls["/org/changes/$id"] = `/org/changes/${new URL((await change).url()).pathname.split("/").at(-2)!}`;
  const submitted = await (await change).json();
  expect(submitted.status).toBe("IN_APPROVAL");
  expect(submitted.approvalSteps.length).toBeGreaterThan(0);
  urls["/approvals/$approvalId"] = `/approvals/org_change:${submitted.id as string}`;
  await expect(renameInput).toBeHidden();

  await go(admin, urls["/people/$id"]!);
  await admin.getByRole("button", { name: "계정 초대", exact: true }).click();
  await stepUp(admin.getByRole("dialog", { name: "계정 초대" }), "패스키로 확인하고 계정 초대", admin.getByLabel("일회용 코드"));
  const subject = await firstSignIn(admin.context().browser()!, await takeCode(admin));
  subject.setDefaultTimeout(30_000);
  try {
    await go(subject, "/account/privacy");
    await chooseRadio(subject.getByRole("main"), new RegExp(t("account.privacy.information.TENANT")));
    await subject.getByRole("checkbox", { name: new RegExp(`^${t("account.privacy.kind.ACCESS")} ·`) }).press("Space");
    await subject.getByLabel(t("account.privacy.detail"), { exact: false }).fill("가상 성능 측정용 열람 요구");
    const filed = subject.waitForResponse(r => r.request().method() === "POST" && new URL(r.url()).pathname === "/api/v1/privacy/rights-requests");
    await subject.getByRole("button", { name: t("account.privacy.submit"), exact: true }).click();
    expect((await filed).status()).toBe(200);
    urls["/account/privacy/intake/$id"] = `/account/privacy/intake/${(await (await filed).json()).id as string}`;
  } catch (error) { await subject.context().close(); throw error; }

  await go(admin, "/payroll/setup");
  // Console sets a pay group up inline on the page, not in a sheet.
  const setup = admin.getByRole("main"), payGroup = "가상 성능 급여";
  await setup.getByRole("combobox", { name: t("payroll.entity") }).selectOption(urls["/org/entities/$id"]!.split("/").at(-1)!);
  await setup.getByLabel(t("payroll.setup.name"), { exact: false }).fill(payGroup);
  const pay = setup.getByRole("group", { name: t("payroll.payDateRule"), exact: false });
  await pay.getByLabel(t("payroll.setup.month"), { exact: false }).selectOption("0");
  await pay.getByLabel(t("payroll.setup.day"), { exact: false }).selectOption("LAST_DAY");
  await pay.getByLabel(t("payroll.setup.holiday"), { exact: false }).selectOption("PREVIOUS");
  for (const period of ["basePeriod", "variablePeriod"] as const) {
    const group = setup.getByRole("group", { name: t(`payroll.${period}`), exact: false });
    await group.getByLabel(t("payroll.setup.month"), { exact: false }).selectOption("0");
    await group.getByLabel(t("payroll.setup.startDay"), { exact: false }).selectOption("FIRST");
  }
  await setup.getByLabel(t("payroll.proration"), { exact: false }).selectOption("CALENDAR_DAYS");
  await setup.getByLabel(t("payroll.channel"), { exact: false }).selectOption("ATTESTATION_ONLY");
  await setup.getByLabel(t("payroll.sensitive"), { exact: false }).selectOption("false");
  await setup.getByRole("checkbox", { name: t("payroll.rule.MONTHLY"), exact: true }).press("Space");
  const groupSaved = admin.waitForResponse(r => r.request().method() === "POST" && new URL(r.url()).pathname === "/api/v1/payroll/pay-groups");
  await setup.getByRole("button", { name: commitLabel({ kind: "payGroup", mode: "save" }), exact: true }).click();
  expect((await groupSaved).status()).toBe(201);
  await expect(setup.getByText(t("payroll.setup.saved", { name: payGroup }), { exact: true })).toBeVisible();

  await go(admin, "/payroll/runs/new");
  await chooseRadio(admin.getByRole("main"), new RegExp(`^${payGroup}`));
  await chooseRadio(admin.getByRole("main"), new RegExp(`^${t("payroll.create.kind.REGULAR")}$`));
  const runSaved = admin.waitForResponse(r => r.request().method() === "POST" && new URL(r.url()).pathname === "/api/v1/payroll/runs");
  await admin.getByRole("button", { name: t("payroll.create.submit"), exact: true }).click();
  expect((await runSaved).status()).toBe(201);
  const run = await (await runSaved).json();
  await admin.waitForURL(`/payroll/runs/${run.id as string}`);
  urls["/payroll/runs/$id"] = new URL(admin.url()).pathname;
  urls["/payroll/employees/$employeeId"] = `${urls["/people/$id"]!.replace("/people/", "/payroll/employees/")}?${new URLSearchParams({ period: run.attribution_month, pay_date: run.pay_date })}`;
  // The invited employee's session stays open: the route-load run measures the evaluation routes as this account.
  return subject;
}

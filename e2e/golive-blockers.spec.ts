// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fits } from "./a11y";
import { tenantNameField, firstSignIn, go, option, takeCode, tenantOnboardSubmit, tenantSlugField, unique, vendorPage } from "./flows";
import { finishWorkplace, startOperations, typeBusiness, typeCertificate, workplaceSheet } from "./setup-flows";
import { forgetResize } from "./stability";
import { addDepartments } from "./structure-flows";

test.beforeAll(() => loadCatalog("ko"));

test("a solo administrator sees a missing business registration listed, never held, and adds it", async ({ browser }) => {
  const vendor = await vendorPage(browser);
  await go(vendor, "/platform");
  await vendor.getByRole("button", { name: "고객 계정 개설" }).click();
  await tenantNameField(vendor).fill("등록준비");
  await tenantSlugField(vendor).fill(unique("registration"));
  await tenantOnboardSubmit(vendor).click();
  const admin = await firstSignIn(browser, await takeCode(vendor));
  await go(admin, "/org/entities/new");
  // The name alone: a certificate typed in part is kept as one, and is then to be confirmed instead of missing.
  await option(admin, "사업자 구분", "법인사업자").click();
  await admin.getByRole("main").getByRole("textbox", { name: t("entityCreate.field.corpName") }).fill("주식회사 등록준비");
  await admin.getByRole("button", { name: "다음", exact: true }).click();
  await admin.getByRole("button", { name: "다음: 등기·대표자" }).click();
  await admin.getByRole("button", { name: "다음", exact: true }).click();
  await admin.getByRole("button", { name: "법인만 등록", exact: true }).click();
  await expect(admin.getByRole("heading", { name: "주식회사 등록준비", level: 1 })).toBeVisible();
  await go(admin, "/");
  const entityStep = admin.locator('[data-step]').filter({ hasText: "법인 등록" });
  // Structure is asked for where it is used: the step reads as something to look at, never as required.
  await expect(entityStep.locator('[data-step-state]')).toHaveText("확인");
  await expect(entityStep.getByRole("link", { name: "사업자등록 추가", exact: true })).toHaveCount(1);
  await expect(entityStep).toContainText("법인에 사업자등록을 추가합니다");
  await go(admin, "/setup/go-live");
  await expect(admin.locator('[data-blocker-row="entity_without_registration"]')).toHaveCount(0);
  const line = admin.getByRole("main").getByText("사업자등록이 없는 법인 1곳", { exact: true });
  await expect(line).toBeVisible();
  const fix = admin.getByRole("main").getByRole("link", { name: /사업자등록 추가.*등록준비/ });
  await expect(fix).toHaveCount(1);
  await admin.setViewportSize({ width: 390, height: 844 });
  await forgetResize(admin);
  await admin.locator("html").evaluate(el => { el.dataset.theme = "dark"; });
  await fits(admin, "go-live registration blocker");
  await fix.click();
  await admin.getByRole("link", { name: "첫 사업장과 등록증 입력" }).click();
  const sheet = workplaceSheet(admin);
  await sheet.getByLabel("사업장 이름").fill("본점");
  await option(admin, "사업자등록", "이 사업장의 등록증").click();
  await typeCertificate(admin, { brn: null, name: "주식회사 등록준비", road: "서울특별시 강남구 테헤란로 152", zip: "06236" });
  await typeBusiness(admin);
  await fits(admin, "pending registration entry");
  const registered = admin.waitForResponse(response => response.request().method() === "POST" && /\/legal-entities\/[^/]+\/registrations$/.test(new URL(response.url()).pathname));
  await finishWorkplace(admin, "본점", true);
  const response = await registered;
  expect(response.status()).toBe(201);
  expect((await response.json()).record).toMatchObject({ brn: null, brn_pending_reason: "NEW_REGISTRATION_PENDING" });
  await go(admin, "/");
  await expect(entityStep).not.toContainText("법인에 사업자등록을 추가합니다");
  await expect(entityStep.getByRole("link", { name: "사업자등록 추가", exact: true })).toHaveCount(0);
  await go(admin, "/org");
  await addDepartments(admin, "본점", ["본사"]);
  await go(admin, "/setup/go-live");
  await expect(line).toHaveCount(0);
  await startOperations(admin);
});

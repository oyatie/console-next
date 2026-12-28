// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Page } from "@playwright/test";
import { grantAccess } from "./access-flows";
import { tenantInSetup } from "./setup-flows";
import { chooseRadio, go, registerEmployee, stepUp, firstSignIn, takeCode, reloadAndWait } from "./flows";
import { fits, expectAccessible } from "./a11y";
import { clearShifts } from "./stability";

/** An employee record and its own account's first sign-in code. */
async function employeeAccount(admin: Page, name: string, number: string) {
  await registerEmployee(admin, { name, number, unit: "본점" });
  await admin.getByRole("button", { name: "계정 초대" }).click();
  await stepUp(admin.getByRole("dialog", { name: "계정 초대" }), "패스키로 확인하고 계정 초대", admin.getByLabel("로그인 코드", { exact: true }));
  return takeCode(admin);
}

test("linked subject files an HR rights request with a real passkey during setup", async ({ browser }) => {
  // The executive colleague plays no part here, so it is invited with nothing.
  const { admin, exec } = await tenantInSetup(browser, "rightsco", "모의테스트상사", false, "본점", "none");
  await go(admin, "/account/privacy");
  await expect(admin.getByText("현재 이 계정에서 접수할 수 있는 권리 요구가 없습니다", { exact: true })).toBeVisible();
  // A request reaches the inbox of someone who can decide it: a person other than the subject, holding 인사기본
  // 등록·수정 over them. The operator account is no employee's, so it is never that person; an HR employee's account,
  // granted from the setup phase, is.
  const handlerCode = await employeeAccount(admin, "이담당", "PR-002");
  await grantAccess(admin, "이담당", "hr");
  const handler = await firstSignIn(browser, handlerCode);
  const subject = await firstSignIn(browser, await employeeAccount(admin, "김요구", "PR-001"));
  // The handler is looking at 할 일 when the request is filed.
  await handler.evaluate(clearShifts);
  await go(handler, "/inbox");
  const held = handler.getByRole("button", { name: /^새 항목 \d+건 · 새로 고침$/ });
  const optionsResponse = subject.waitForResponse(response => response.url().endsWith("/privacy/rights-requests/options"));
  await go(subject, "/account/privacy");
  const response = await optionsResponse;
  expect(response.ok()).toBe(true);
  const options = await response.json();
  expect(options.controllers).toEqual([{ code: "TENANT" }]);
  expect(options.kinds.map((kind: { code: string }) => kind.code)).not.toContain("AUTOMATED_DECISION");
  await chooseRadio(subject.getByRole("main"), /내 인사 정보/);
  await subject.getByRole("checkbox", { name: /열람/ }).press("Space");
  await subject.getByRole("textbox", { name: /내용/ }).fill("인사 기록");
  for (const theme of ["light", "dark"]) {
    await subject.setViewportSize({ width: 390, height: 844 });
    await subject.locator("html").evaluate((el, value) => { el.dataset.theme = value; }, theme);
    await fits(subject, `privacy filing ${theme}`);
  }
  await expectAccessible(subject, "privacy filing");
  const heldBefore = await held.count() ? await held.textContent() : null;
  const posted = subject.waitForResponse(r => r.url().endsWith("/privacy/rights-requests") && r.request().method() === "POST");
  await subject.getByRole("button", { name: "요구 접수", exact: true }).click();
  const result = await posted;
  expect(result.ok()).toBe(true);
  const receipt = await result.json();
  expect(receipt.receipt.identity_method).toBe("PASSKEY");
  expect(receipt.kinds.ACCESS.due.on).toBe(options.kinds.find((kind: { code: string }) => kind.code === "ACCESS").due_on);
  // The filed receipt opens as its own record, headed by its number (the list's rows name it without a heading).
  await expect(subject.getByRole("heading", { name: receipt.receipt_no, exact: true })).toBeVisible();
  await reloadAndWait(subject);
  await expect(subject.getByRole("textbox", { name: /내용/ })).toHaveValue("");
  await expect(subject.getByRole("row").filter({ hasText: receipt.receipt_no })).toBeVisible();
  await expect(subject.getByRole("row").filter({ hasText: receipt.receipt_no })).toContainText("접수됨");
  await subject.evaluate(clearShifts);
  // The open inbox learns of the request at once and, rather than move rows between inputs, offers it behind its notice.
  await expect.poll(() => held.textContent()).not.toBe(heldBefore);
  await held.click();
  const intake = handler.getByRole("row").filter({ hasText: receipt.receipt_no });
  await expect(intake).toContainText("권리 요구");
  await expect(intake).toContainText("D-10");
  await expect(intake).toContainText("김요구");
  await expect(intake).toContainText("열람");
  await expect(intake.getByRole("link")).toHaveCount(1);
  for (const theme of ["light", "dark"]) {
    await handler.locator("html").evaluate((el, value) => { el.dataset.theme = value; }, theme);
    await fits(handler, `privacy intake ${theme}`);
  }
  await expectAccessible(handler, "privacy intake");
  await intake.getByRole("link").click();
  await expect(handler.getByRole("heading", { name: "권리 요구 접수 내역", exact: true })).toBeVisible();
  await expect(handler.getByText("김요구", { exact: true }).last()).toBeVisible();
  await expect(handler.getByText("인사 기록", { exact: true })).toBeVisible();
  for (const theme of ["light", "dark"]) {
    await handler.locator("html").evaluate((el, value) => { el.dataset.theme = value; }, theme);
    await fits(handler, `intake receipt ${theme}`);
  }
  await expectAccessible(handler, "intake receipt");
  await subject.context().close();
  await handler.context().close();
  await exec.context().close();
  await admin.context().close();
});

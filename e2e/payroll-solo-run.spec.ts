// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { commitLabel } from "../apps/web/src/ui/composer/actions";
import { bootKo } from "../packages/i18n/src/catalogs/boot";
import { apiOf, bearerOf } from "./helpers/api";
import { officeSchedule } from "./helpers/attendance-records";
import { eraseCustomer } from "./helpers/erase";
import { firstSignIn, go, kstDate, registerEmployee, stepUp, takeCode, unique } from "./flows";
import { startOperations, tenantInSetup } from "./setup-flows";

test.beforeAll(() => loadCatalog("ko"));

const today = kstDate();
// The month before this one: closed in full, paid in arrears at the end of this month.
const lastMonth = new Date(Date.UTC(Number(today.slice(0, 4)), Number(today.slice(5, 7)) - 2, 1)).toISOString().slice(0, 7);

// A company whose only administrator is a vendor-made account, linked to no one: from closed attendance to an issued
// payslip through the screens, with no second person. The month's attendance closes; payroll reads it as closed (no
// import of hours); HR enters the salary bank account and the employee confirms it; the only holder approves on a
// recorded exception after linking their account to an administrator record from the approval itself.
test("one administrator pays a month from closed attendance to issued payslips", { tag: ["@payroll", "@first-run"] }, async ({ browser, request }) => {
  test.setTimeout(1_200_000); // a tenant set up through the screens, then a month of payroll from close to payslip
  const slug = "solopay";
  const { admin } = await tenantInSetup(browser, slug, "Solo Payroll Co", false, "HQ", "none");
  const bearer = bearerOf(admin);
  const api = apiOf(admin, bearer);
  const worker = "Jimin Han";
  await registerEmployee(admin, { name: worker, number: "P-0001", unit: "HQ", hired: kstDate(-120) });
  // The employee has an account, so the payslip reaches them.
  await admin.getByRole("button", { name: t("accounts.invite"), exact: true }).click();
  await stepUp(admin.getByRole("dialog", { name: t("accounts.invite") }), t("uiOverrideSheet.stepUp", { action: t("accounts.invite") }), admin.getByLabel(bootKo["common.oneTimeCode"], { exact: true }));
  const staff = await firstSignIn(browser, await takeCode(admin));
  const staffBearer = bearerOf(staff);
  await officeSchedule(admin, "direct", `${lastMonth}-01`);
  await startOperations(admin);
  const people = (await (await api("/employees?limit=10")).json()) as { items: { id: string; name: string; employee_number?: string }[] };
  const employee = people.items.find((p) => p.name === worker)!;

  await test.step("record and close last month's attendance", async () => {
    const month = (await (await api(`/attendance/people/${employee.id}/month?month=${lastMonth}`)).json()) as { days: { date: string; plan: { kind: string } }[] };
    const cells = month.days.filter((d) => d.plan.kind === "WORK").map((d) => ({ employee_id: employee.id, work_date: d.date, value: "=" }));
    const filled = await api("/attendance/entries", "POST", { cells, source: "MANUAL", evidence: { kind: "PAPER_SHEET" } }, { "Idempotency-Key": `solopay-fill-${employee.id}` });
    expect(filled.status(), await filled.text()).toBe(201);
    await go(admin, `/attendance?tab=close&month=${lastMonth}`);
    await admin.getByRole("button", { name: t("attendance.close.confirmButton"), exact: true }).first().click();
    const attest = admin.getByRole("checkbox", { name: t("attendance.close.attestLabel"), exact: true });
    await attest.press("Space");
    await expect(attest).toBeChecked();
    const closed = admin.waitForResponse((r) => r.request().method() === "POST" && new URL(r.url()).pathname === "/api/v1/attendance/closes");
    await admin.getByRole("dialog").getByRole("button", { name: commitLabel({ kind: "attendanceClose", mode: "complete" }), exact: true }).click();
    expect((await closed).status()).toBe(201);
  });

  const run = await test.step("a pay group paid at month end for the month before, and its run", async () => {
    const groups = await (await api("/payroll/pay-groups")).json();
    const group = await api("/payroll/pay-groups", "POST", {
      legal_entity_id: groups.legal_entities[0].id, name: "Monthly",
      pay_date_rule: { day: "LAST_DAY", month_offset: 0, non_business_day: "PREVIOUS" },
      base_period: { start_day: "FIRST", month_offset: -1 }, variable_period: { start_day: "FIRST", month_offset: -1 },
      proration: "CALENDAR_DAYS", channel: "ATTESTATION_ONLY", sensitive: false, pay_basis_allowed: ["MONTHLY"],
    });
    expect(group.status(), await group.text()).toBe(201);
    const created = await api("/payroll/runs", "POST", { pay_group_id: (await group.json()).id, kind: "REGULAR" });
    expect(created.status(), await created.text()).toBe(201);
    const body = (await created.json()) as { id: string; period_start: string; variable_period_start: string };
    expect(body.variable_period_start).toBe(`${lastMonth}-01`);
    return body.id;
  });

  await test.step("the run's attendance close passes on closed attendance alone", async () => {
    await go(admin, `/payroll/runs/${run}`);
    await admin.getByRole("button", { name: t("payrollRun.cta.closeAttendance"), exact: true }).first().click();
    const sheet = admin.getByRole("dialog");
    const attest = sheet.getByRole("checkbox", { name: t("payrollRun.closeAttendance.attest"), exact: true });
    await attest.press("Space");
    await expect(attest).toBeChecked();
    const closed = admin.waitForResponse((r) => r.request().method() === "POST" && new URL(r.url()).pathname === `/api/v1/payroll/runs/${run}/close-attendance`);
    await sheet.getByRole("button", { name: commitLabel({ kind: "payrollRun", mode: "complete" }), exact: true }).click();
    const response = await closed;
    expect(response.status(), await response.text()).toBe(200);
    expect((await response.json()).run.status).toBe("ATTENDANCE_CLOSED");
  });

  await test.step("HR enters the salary bank account on the person, and the employee confirms it", async () => {
    await go(admin, `/people/${employee.id}`);
    await admin.getByRole("button", { name: t("identifiers.bank.record"), exact: true }).click();
    const sheet = admin.getByRole("dialog", { name: t("identifiers.bank.title") });
    // Each field's name is its label and the required mark: "은행" alone also matches "은행코드".
    const field = (label: string) => sheet.getByRole("textbox", { name: new RegExp(`^${label}\\s`) });
    await field(t("identifiers.bank.bankName")).fill("Synthetic Bank");
    await field(t("identifiers.bank.bankCode")).fill("004");
    await field(t("identifiers.bank.number")).fill("12345678901234");
    await field(t("identifiers.bank.holder")).fill(worker);
    const saved = admin.waitForResponse((r) => r.request().method() === "PUT" && new URL(r.url()).pathname === `/api/v1/employees/${employee.id}/bank-account`);
    await sheet.getByRole("button", { name: commitLabel({ kind: "profile", mode: "save", count: 1 }), exact: true }).click();
    expect((await saved).ok()).toBe(true);
    await expect(admin.getByText(t("identifiers.bank.unconfirmed"), { exact: true })).toBeVisible();
    // HR's entry waits for the employee: the bank file carries it once they confirm it with their passkey.
    await go(staff, "/account");
    const confirmed = staff.waitForResponse((r) => r.request().method() === "PATCH" && new URL(r.url()).pathname === "/api/v1/me/profile");
    await staff.getByRole("button", { name: t("account.selfEdit.bankConfirm"), exact: true }).click();
    expect((await confirmed).ok()).toBe(true);
    await expect(staff.getByText(t("account.selfEdit.bankUnconfirmed"), { exact: true })).toHaveCount(0);
  });

  await test.step("calculate from the wage source and request approval", async () => {
    await go(admin, `/payroll/runs/${run}`);
    await admin.getByRole("button", { name: t("payrollRun.cta.calculate"), exact: true }).first().click();
    const sheet = admin.getByRole("dialog");
    const csv = [
      "employee_id,employee_number,expected_revision,source_ref,monthly_gross_pay_won,table_version,monthly_income_tax_won,local_income_tax_won,base_pay_won,overtime_pay_won,meal_allowance_won,taxable_won,pension_standard_monthly_income_won",
      `${employee.id},${employee.employee_number ?? "P-0001"},0,PAY-${lastMonth},3000000,manual-${lastMonth},74350,7430,3000000,,,,`,
    ].join("\n");
    await sheet.getByLabel(t("payrollRun.source.label")).setInputFiles({ name: "wage.csv", mimeType: "text/csv", buffer: Buffer.from(csv) });
    // With a source file the sheet records the sources and calculates from them in one command.
    const calculated = admin.waitForResponse((r) => r.request().method() === "POST" && new URL(r.url()).pathname === `/api/v1/payroll/runs/${run}/wage-sources`);
    await sheet.getByRole("button", { name: commitLabel({ kind: "payrollRun", mode: "calculate" }), exact: true }).click();
    const response = await calculated;
    expect(response.status(), await response.text()).toBeLessThan(300);
    await expect.poll(async () => (await (await api(`/payroll/runs/${run}`)).json()).run.status).toBe("CALCULATED");
    await go(admin, `/payroll/runs/${run}`);
    await admin.getByRole("button", { name: t("payroll.run.requestApproval"), exact: true }).first().click();
    const submitted = admin.waitForResponse((r) => r.request().method() === "POST" && new URL(r.url()).pathname === `/api/v1/payroll/runs/${run}/submit`);
    await admin.getByRole("dialog").getByRole("button", { name: commitLabel({ kind: "payrollRun", mode: "request" }), exact: true }).click();
    expect((await submitted).status()).toBe(200);
  });

  await test.step("the only administrator links to a person and approves alone", async () => {
    await go(admin, `/approvals/${encodeURIComponent(`payroll_run:${run}`)}`);
    // Linked to no one: the document says why it cannot be decided, and offers the link in place.
    await admin.getByRole("button", { name: t("people.linkMine.title"), exact: true }).click();
    // One command creates the person record and links the account: nothing else is written.
    const linked = admin.waitForResponse((r) => r.request().method() === "POST" && new URL(r.url()).pathname === "/api/v1/users/me/own-record");
    await admin.getByRole("button", { name: t("uiOverrideSheet.stepUp", { action: t("people.linkMine.create") }), exact: true }).click();
    expect((await linked).status()).toBe(201);
    await admin.getByRole("button", { name: t("approvals.sole.open"), exact: true }).click();
    const dialog = admin.getByRole("dialog", { name: t("approvals.sole.open"), exact: true });
    const acknowledge = dialog.getByRole("checkbox");
    await acknowledge.press("Space");
    await expect(acknowledge).toBeChecked();
    const decided = admin.waitForResponse((r) => r.request().method() === "POST" && /\/api\/v1\/approvals\/[^/]+\/decision$/.test(new URL(r.url()).pathname));
    await dialog.getByRole("button", { name: t("uiOverrideSheet.stepUp", { action: t("approvals.sole.approve") }), exact: true }).click();
    const response = await decided;
    expect(response.status(), await response.text()).toBe(200);
    expect((await response.json()).decision).toBe("APPROVED");
    const exceptions = await (await api(`/payroll/runs/${run}`)).json();
    expect(exceptions.run.status).toBe("APPROVED");
  });

  await test.step("pay and issue the payslips", async () => {
    const scheduled = await api(`/payroll/runs/${run}/schedule-disbursement`, "POST", { scheduled_at: `${kstDate(3)}T10:00:00+09:00` });
    expect(scheduled.status(), await scheduled.text()).toBe(201);
    for (const status of ["SUBMITTED_TO_BANK", "PAID"]) {
      const attested = await api(`/payroll/runs/${run}/disbursement/attest`, "POST", { status });
      expect(attested.status(), await attested.text()).toBe(200);
    }
    await go(admin, `/payroll/runs/${run}`);
    await admin.getByRole("button", { name: t("payrollRun.cta.issuePayslips"), exact: true }).first().click();
    const issued = admin.waitForResponse((r) => r.request().method() === "POST" && new URL(r.url()).pathname === `/api/v1/payroll/runs/${run}/issue-payslips`);
    await admin.getByRole("dialog").getByRole("button", { name: commitLabel({ kind: "payrollRun", mode: "issue" }), exact: true }).click();
    const response = await issued;
    expect(response.status(), await response.text()).toBeLessThan(300);
    // The employee opens it.
    await go(staff, "/payslips");
    await expect(staff.getByText(t("payslip.netPay")).first()).toBeVisible();
  });

  await test.step("the customer leaves: everything it used is erased", async () => {
    const leave = await apiOf(staff, staffBearer)("/api/v2/leave/requests", "POST", {
      leave_type: "annual", idempotency_key: crypto.randomUUID(), start_date: kstDate(7), end_date: kstDate(7),
    });
    expect(leave.status(), await leave.text()).toBe(201);
    const document = await admin.request.post("/api/v1/entity-documents", {
      headers: { authorization: bearer() },
      multipart: { kind: "BIZ_REG_CERT", file: { name: "certificate.pdf", mimeType: "application/pdf", buffer: Buffer.from("%PDF-1.4\n%%EOF\n") } },
    });
    expect(document.status(), await document.text()).toBe(201);
    await eraseCustomer(browser, request, "Solo Payroll Co", unique(slug));
    expect((await api("/employees?limit=1")).status()).toBe(401);
  });
});

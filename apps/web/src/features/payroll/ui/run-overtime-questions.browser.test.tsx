// SPDX-License-Identifier: LicenseRef-Proprietary
import { test } from "vitest";
import { expect } from "@playwright/test";
import { t } from "@console/i18n";
import { fmtMinutes } from "@console/i18n/format";
import { pressOnceDrawn } from "../../../lib/browser-test";
import { at, id, RUN, runDetail, serveRun, serveRuns } from "./run-page.browser-harness";

const run = serveRuns("run-overtime-questions");

const question = (value: number, status: string) => ({ id: id(20), run_id: RUN, line_id: id(9), employee_id: id(10), employee_display_name: "Someone",
  kind: "OVERTIME_ALLOWANCE", severity: "warn", amount_delta_won: null, summary_ko: "", linked_refs: [], detail: { overtime_hours: value },
  status, resolved_by: null, resolved_at: null, resolved_reason: null, carried_from_run_id: null, created_at: at });

// The approver sees everyone whose confirmed overtime the run pays nothing for, not only those on the page.
test("the approver reads whose confirmed overtime gets nothing, and nothing where every hour is paid", async () => {
  const { page, url } = run();
  let overtime: object | null = { people: 61, minutes: 15_000 };
  await serveRun(page, () => ({ ...runDetail("SUBMITTED", 840_000), overtime_without_pay: overtime }));
  await page.goto(url + "?at=" + encodeURIComponent(`/payroll/runs/${RUN}`));
  await page.getByRole("button", { name: t("payrollRun.cta.decide") }).first().click({ timeout: 15_000 });
  const line = page.getByRole("dialog", { name: t("payrollRun.cta.decide") }).getByText(t("approvals.payrollFact.overtime_without_pay"));
  await expect(line.locator("xpath=following-sibling::dd[1]"))
    .toHaveText(t("payrollRun.overtime.summary", { count: 61, hours: fmtMinutes(15_000) }));
  overtime = null;
  await page.evaluate("readAgain()");
  await expect(line).toHaveCount(0);
}, 60_000);

// A pay that names no overtime is not one that names 0 won, and an older server says nothing of it.
test("a question about hours says what the pay has for them", async () => {
  const { page, url } = run();
  const amounts = { Named: 60_000, Zero: 0, None: null, Older: undefined };
  await serveRun(page, () => ({ ...runDetail("CALCULATED", 840_000), exceptions_open: 4, exceptions_total: 4 }));
  await page.route("**/api/v1/payroll/runs/*/exceptions?*", route => route.fulfill({ json: { decision_version: "v", total: 4, open: 4, limit: 50, offset: 0,
    items: Object.entries(amounts).map(([name, won], n) => ({ id: id(20 + n), run_id: RUN, line_id: id(30 + n), employee_id: id(40 + n), employee_display_name: name,
      kind: "OVERTIME_ALLOWANCE", severity: "warn", amount_delta_won: null, overtime_pay_won: won, summary_ko: "", linked_refs: [], detail: { overtime_hours: 4 },
      status: "OPEN", resolved_by: null, resolved_at: null, resolved_reason: null, carried_from_run_id: null, created_at: at })) } }));
  await page.goto(url + "?at=" + encodeURIComponent(`/payroll/runs/${RUN}`));
  await page.getByRole("button", { name: t("payrollRun.tool.exceptions") }).first().click({ timeout: 15_000 });
  const asked = t("payrollRun.exceptions.overtimeSummary", { summary: t("payrollRun.exceptions.kind.OVERTIME_ALLOWANCE"), hours: 4 });
  const inPay = (won: string) => t("payrollRun.exceptions.overtimeInPay", { amount: t("payroll.employee.won", { amount: won }) });
  for (const text of [`${asked} · ${inPay("60,000")}`, `${asked} · ${inPay("0")}`, `${asked} · ${t("payrollRun.exceptions.overtimeNotInPay")}`, asked]) {
    await expect(page.getByText(text, { exact: true })).toBeVisible();
  }
}, 60_000);

test("a refusal about the pay source goes away once the run is calculated from another one", async () => {
  const { page, url } = run();
  let version = "v1";
  await serveRun(page, () => ({ ...runDetail("CALCULATED", 840_000), exceptions_open: 1, exceptions_total: 1 }));
  await page.route("**/api/v1/payroll/runs/*/exceptions?*", route => route.fulfill({ json: { decision_version: version, total: 1, open: 1, limit: 50, offset: 0, items: [question(4, "OPEN")] } }));
  await page.route("**/api/v1/payroll/runs/*/exceptions/*/resolve", route => route.fulfill({ status: 422, json: { error: { code: "payroll_held_overtime_unverified", message: "" } } }));
  await page.goto(url + "?at=" + encodeURIComponent(`/payroll/runs/${RUN}`));
  await page.getByRole("button", { name: t("payrollRun.tool.exceptions") }).first().click({ timeout: 15_000 });
  await page.getByRole("button", { name: t("payrollRun.exceptions.confirm"), exact: true }).click();
  const refusal = page.getByRole("alert").filter({ hasText: t("payrollRun.error.payroll_held_overtime_unverified") });
  await expect(refusal).toBeVisible();
  version = "v2";
  await page.evaluate("readAgain()");
  await expect(refusal).toHaveCount(0);
}, 60_000);

// Somebody else calculates the run again while its open question is on screen: four hours have become forty.
test.each(["CONFIRM", "HOLD"] as const)("%s of hours that a recalculation changed is refused, and only a later press answers the ones on screen", async action => {
  const { page, url } = run();
  let hours = 4;
  const sent: string[] = [];
  await serveRun(page, () => ({ ...runDetail("CALCULATED", 840_000), exceptions_open: 1, exceptions_total: 1 }));
  await page.route("**/api/v1/payroll/runs/*/exceptions?*", route => route.fulfill({ json: { decision_version: `hours-${hours}`,
    total: 1, open: 1, limit: 50, offset: 0, items: [question(hours, "OPEN")] } }));
  await page.route("**/api/v1/payroll/runs/*/exceptions/*/resolve", route => {
    const answer = route.request().postDataJSON();
    expect(answer.action).toBe(action);
    sent.push(answer.expected_version);
    return answer.expected_version === `hours-${hours}` ? route.fulfill({ json: {} })
      : route.fulfill({ status: 409, json: { error: { code: "stale_version", message: "" } } });
  });
  const summary = (value: number) => t("payrollRun.exceptions.overtimeSummary", { summary: t("payrollRun.exceptions.kind.OVERTIME_ALLOWANCE"), hours: value });
  await page.goto(url + "?at=" + encodeURIComponent(`/payroll/runs/${RUN}`));
  await page.getByRole("button", { name: t("payrollRun.tool.exceptions") }).first().click({ timeout: 15_000 });
  await expect(page.getByText(summary(4), { exact: true })).toBeVisible();
  let button = page.getByRole("button", { name: t("payrollRun.exceptions.confirm"), exact: true });
  if (action === "HOLD") {
    await page.getByRole("button", { name: t("payrollRun.exceptions.hold"), exact: true }).click();
    const form = page.getByRole("dialog", { name: t("payrollRun.exceptions.hold") });
    await expect(form).toContainText(summary(4));
    await form.getByRole("textbox").fill("Next month");
    button = form.locator('button[type="submit"]');
  }
  await expect(button).toBeEnabled();
  hours = 40;
  if (action === "HOLD") {
    // Read again behind the form: its answer is still about the hours it opened over.
    await page.evaluate("readAgain()");
    await expect(page.getByRole("dialog")).toContainText(summary(40));
  }
  const second = pressOnceDrawn(button, t("payrollRun.error.stale_version"), summary(40));
  await button.click();
  await second;
  await expect(button).toBeEnabled();
  expect(sent).toEqual(["hours-4"]);
  await button.click();
  await expect.poll(() => sent).toEqual(["hours-4", "hours-40"]);
}, 60_000);

// Somebody else calculates the run again while an answer is on its way: the question it answered is open again.
test("an answer that arrives after a recalculation does not show the question as answered", async () => {
  const { page, url } = run();
  let hours = 4;
  await serveRun(page, () => ({ ...runDetail("CALCULATED", 840_000), exceptions_open: 1, exceptions_total: 1 }));
  await page.route("**/api/v1/payroll/runs/*/exceptions?*", route => route.fulfill({ json: { decision_version: `hours-${hours}`,
    total: 1, open: 1, limit: 50, offset: 0, items: [question(hours, "OPEN")] } }));
  let arrive = () => {};
  const arrived = new Promise<void>(done => { arrive = done; });
  await page.route("**/api/v1/payroll/runs/*/exceptions/*/resolve", async route => {
    await arrived;
    await route.fulfill({ json: question(4, "CONFIRMED") });
  });
  const summary = (value: number) => page.getByText(t("payrollRun.exceptions.overtimeSummary",
    { summary: t("payrollRun.exceptions.kind.OVERTIME_ALLOWANCE"), hours: value }), { exact: true });
  await page.goto(url + "?at=" + encodeURIComponent(`/payroll/runs/${RUN}`));
  await page.getByRole("button", { name: t("payrollRun.tool.exceptions") }).first().click({ timeout: 15_000 });
  const confirm = page.getByRole("button", { name: t("payrollRun.exceptions.confirm"), exact: true });
  await confirm.click();
  hours = 40;
  await page.evaluate("readAgain()");
  await expect(summary(40)).toBeVisible();
  const answer = page.waitForResponse("**/resolve");
  arrive();
  await answer;
  await expect(confirm).toBeEnabled();
  await expect(summary(40)).toBeVisible();
}, 60_000);

// An answered question goes to the end of the list the server reads, so the next person's came up under the pointer.
test("a second click at the same spot answers nobody else's question, and the answered one stays where it was", async () => {
  const { page, url } = run();
  const open = { run_id: RUN, line_id: id(9), kind: "OVERTIME_ALLOWANCE", severity: "warn", amount_delta_won: null, summary_ko: "", linked_refs: [],
    detail: { overtime_hours: 4 }, status: "OPEN", resolved_by: null, resolved_at: null, resolved_reason: null, carried_from_run_id: null, created_at: at };
  const rows = ["First", "Second", "Third", "Fourth"].map((name, n) => ({ ...open, id: id(20 + n), employee_id: id(30 + n), employee_display_name: name }));
  const answered: string[] = [];
  await serveRun(page, () => ({ ...runDetail("CALCULATED", 840_000), exceptions_open: 4 - answered.length, exceptions_total: 4 }));
  // A page of three: the answered question also leaves the page it was on.
  await page.route("**/api/v1/payroll/runs/*/exceptions?*", route => route.fulfill({ json: { decision_version: "v", total: 4, open: 4 - answered.length,
    limit: 3, offset: 0, items: rows.toSorted((a, b) => Number(a.status !== "OPEN") - Number(b.status !== "OPEN")).slice(0, 3) } }));
  await page.route("**/api/v1/payroll/runs/*/exceptions/*/resolve", route => {
    const n = rows.findIndex(row => route.request().url().includes(row.id));
    answered.push(rows[n]!.employee_display_name);
    rows[n] = { ...rows[n]!, status: "CONFIRMED" };
    return route.fulfill({ json: rows[n] });
  });
  const names = () => page.getByRole("heading", { name: /^(First|Second|Third|Fourth)$/ }).allTextContents();
  await page.goto(url + "?at=" + encodeURIComponent(`/payroll/runs/${RUN}`));
  const tab = page.getByRole("button", { name: t("payrollRun.tool.exceptions") }).first();
  await tab.click({ timeout: 15_000 });
  const confirm = page.getByRole("button", { name: t("payrollRun.exceptions.confirm"), exact: true });
  await expect(confirm).toHaveCount(3);
  const spot = (await confirm.first().boundingBox())!;
  const click = () => page.mouse.click(spot.x + spot.width / 2, spot.y + spot.height / 2);
  await click();
  await page.waitForTimeout(400);
  await click();
  await expect(page.getByText(t("payrollRun.exceptions.status.CONFIRMED"), { exact: true })).toBeVisible();
  await expect(confirm.first()).toBeEnabled();
  expect(answered).toEqual(["First"]);
  expect(await names()).toEqual(["First", "Second", "Third", "Fourth"]);
  // Somebody else answers the second and it leaves the page: a press in the frame that moves the third up decides nothing.
  rows[1] = { ...rows[1]!, status: "CONFIRMED" };
  const pressed = page.evaluate(label => new Promise<void>(done => {
    const observer = new MutationObserver(() => {
      if (document.body.textContent.includes("Second")) return;
      observer.disconnect();
      for (const button of document.querySelectorAll("button")) if (button.textContent === label) button.click();
      done();
    });
    observer.observe(document.body, { childList: true, subtree: true, characterData: true });
  }), t("payrollRun.exceptions.confirm"));
  await page.evaluate("readAgain()");
  await pressed;
  expect(await names()).toEqual(["First", "Third", "Fourth"]);
  await expect(confirm.first()).toBeEnabled();
  expect(answered).toEqual(["First"]);
}, 60_000);

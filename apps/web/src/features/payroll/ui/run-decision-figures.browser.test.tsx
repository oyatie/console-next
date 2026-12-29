// SPDX-License-Identifier: LicenseRef-Proprietary
import { test } from "vitest";
import { expect } from "@playwright/test";
import { t } from "@console/i18n";
import { pressOnceDrawn } from "../../../lib/browser-test";
import type { PayrollRun } from "../api";
import { sourceHeaders } from "../domain/wage-source-sheet";
import { at, id, RUN, WORKPLACE, runDetail, serveRun, serveRuns } from "./run-page.browser-harness";

const run = serveRuns("run-decision-figures");

const DECISIONS = [
  ["CALCULATED", "payroll.run.requestApproval", "payroll.run.submitSheetTitle"],
  ["SUBMITTED", "payrollRun.cta.decide", "payrollRun.cta.decide"],
  ["APPROVED", "payrollRun.cta.scheduleDisbursement", "payrollRun.cta.scheduleDisbursement"],
  ["DISBURSEMENT_SCHEDULED", "payrollRun.cta.attestDisbursement", "payrollRun.cta.attestDisbursement"],
] as const satisfies readonly (readonly [PayrollRun["status"], string, string])[];

// The register may be narrowed while someone decides on the run; the server acts on the whole run, so the sheet says so.
test.each(DECISIONS)("the %s run's decision states the whole run while its register is filtered", async (status, action, title) => {
  const { page, url } = run();
  await serveRun(page, search => runDetail(status, 840_000, ["q", "workplace_id", "attention_only"].some(key => search.has(key))));
  for (const workplace of [undefined, WORKPLACE]) {
    await page.goto(url + "?at=" + encodeURIComponent(`/payroll/runs/${RUN}${workplace ? `?workplace=${workplace}` : ""}`));
    if (!workplace) await page.getByLabel(t("payroll.run.findPlaceholder")).fill("Filtered");
    await expect(page.getByText("Filtered Person").first()).toBeVisible({ timeout: 15_000 });
    await page.getByRole("button", { name: t(action) }).first().click();
    const facts = page.getByRole("dialog", { name: t(title) }).locator("dl").first();
    await expect(facts).toContainText(t("payroll.run.personCount", { count: 120 }), { timeout: 15_000 });
    await expect(facts).toContainText(t("payroll.employee.won", { amount: "840,000" }));
    await expect(facts).not.toContainText("7,000");
  }
}, 60_000);

// Somebody else rejects, recalculates and submits the run again while this sheet is open.
test("an approval of figures that changed under the open sheet is refused, and only a later press decides the ones on screen", async () => {
  const { page, url } = run();
  let net = 840_000;
  const sent: string[] = [];
  await serveRun(page, () => runDetail("SUBMITTED", net));
  await page.route("**/api/v1/payroll/runs/*/decision", route => {
    const version = route.request().postDataJSON().expected_version;
    sent.push(version);
    // The first press is refused for a reason that says nothing about the figures.
    const refusal = sent.length === 1 ? "sod_violation" : version === `run-at-${net}` ? undefined : "stale_version";
    return refusal ? route.fulfill({ status: 409, json: { error: { code: refusal, message: "" } } }) : route.fulfill({ json: runDetail("APPROVED", net) });
  });
  await page.goto(url + "?at=" + encodeURIComponent(`/payroll/runs/${RUN}`));
  await page.getByRole("button", { name: t("payrollRun.cta.decide") }).first().click({ timeout: 15_000 });
  const sheet = page.getByRole("dialog", { name: t("payrollRun.cta.decide") });
  await expect(sheet).toContainText("840,000");
  net = 900_000;
  await page.evaluate("readAgain()");
  await expect(sheet).toContainText("900,000");
  const commit = sheet.locator('button[type="submit"]');
  await commit.click();
  await expect(sheet.getByRole("alert")).toContainText(t("payrollRun.error.sod_violation"));
  await expect(commit).toBeEnabled();
  const second = pressOnceDrawn(commit, t("payrollRun.error.stale_version"));
  await commit.click();
  await second;
  await expect(commit).toBeEnabled();
  expect(sent).toEqual(["run-at-840000", "run-at-840000"]);
  await commit.click();
  await expect(sheet).toBeHidden();
  expect(sent).toEqual(["run-at-840000", "run-at-840000", "run-at-900000"]);
}, 60_000);

test("the refusal of a wage file goes away once a corrected one is read", async () => {
  const { page, url } = run();
  await serveRun(page, () => runDetail("ATTENDANCE_CLOSED", 0));
  await page.route("**/api/v1/payroll/runs/*/wage-sources", route => route.fulfill({ status: 409, json: { error: { code: "payroll_source_outdated", message: "" } } }));
  await page.goto(url + "?at=" + encodeURIComponent(`/payroll/runs/${RUN}`));
  await page.getByRole("button", { name: t("payrollRun.cta.calculate") }).first().click({ timeout: 15_000 });
  const sheet = page.getByRole("dialog", { name: t("payrollRun.cta.calculate") });
  const choose = (expected_revision: string) => {
    const row: Record<string, string> = { employee_id: id(10), expected_revision, source_ref: "Reviewed", monthly_gross_pay_won: "3000000",
      table_version: "fixture", monthly_income_tax_won: "0", local_income_tax_won: "0" };
    return sheet.locator('input[type="file"]').setInputFiles({ name: "wages.csv", mimeType: "text/csv",
      buffer: Buffer.from([sourceHeaders, sourceHeaders.map(key => row[key] ?? "")].join("\n")) });
  };
  await choose("0");
  await sheet.locator('button[type="submit"]').click();
  await expect(sheet.getByRole("alert")).toContainText(t("payrollRun.error.payroll_source_outdated"));
  await choose("1");
  await expect(sheet.getByRole("alert")).toHaveCount(0);
}, 60_000);

// Somebody else records the bank submission while this sheet, opened for that step, is still on screen.
test("a payment sheet sends the step it was opened for, and offers the one possible now once that was refused", async () => {
  const { page, url } = run();
  let status = "SCHEDULED";
  const sent: unknown[] = [];
  await serveRun(page, () => ({ ...runDetail("DISBURSEMENT_SCHEDULED", 840_000), disbursement: { id: id(30), run_id: RUN, status, scheduled_at: at,
    attested_by: null, attested_at: null, reason: null, created_at: at, updated_at: at } }));
  await page.route("**/api/v1/payroll/runs/*/disbursement/attest", route => {
    sent.push(route.request().postDataJSON().status);
    if (sent.length === 2) status = "PAID";
    return route.fulfill({ status: 409, json: { error: { code: "invalid_transition", message: "" } } });
  });
  await page.goto(url + "?at=" + encodeURIComponent(`/payroll/runs/${RUN}`));
  const open = page.getByRole("button", { name: t("payrollRun.cta.attestDisbursement") }).first();
  await open.click({ timeout: 15_000 });
  const sheet = page.getByRole("dialog", { name: t("payrollRun.cta.attestDisbursement") });
  const steps = sheet.getByRole("radio");
  await expect(steps).toHaveCount(1);
  status = "SUBMITTED_TO_BANK";
  const read = page.waitForResponse(`**/api/v1/payroll/runs/${RUN}*`);
  await page.evaluate("readAgain()");
  await read;
  const commit = sheet.locator('button[type="submit"]');
  await expect(steps).toHaveCount(1);
  // The second press of a double click lands as the refusal shows the next step: that step is not taken unseen.
  const second = pressOnceDrawn(commit, t("crud.refused.stale_revision"));
  await commit.click();
  await second;
  await expect(sheet.getByRole("alert")).toContainText(t("crud.refused.stale_revision"));
  await expect(steps).toHaveCount(2);
  await expect(sheet.getByRole("radio", { name: t("payrollRun.disbursement.status.PAID") })).toBeChecked();
  await expect(commit).toBeEnabled();
  expect(sent).toEqual(["SUBMITTED_TO_BANK"]);
  // Somebody else is first once more, and the run is paid: nothing is left to record.
  await commit.click();
  await expect(steps).toHaveCount(0);
  await expect(commit).toHaveCount(0);
  expect(sent).toEqual(["SUBMITTED_TO_BANK", "PAID"]);
}, 60_000);

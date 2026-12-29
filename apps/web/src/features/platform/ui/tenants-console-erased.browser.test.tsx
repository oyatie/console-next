// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, test } from "vitest";
import { expect as element } from "@playwright/test";
import { t } from "@console/i18n";
import { fmtDate, fmtDateTime } from "@console/i18n/format";
import type { Page } from "../../../lib/browser-test";
import { AT, failure, id } from "../../../../../../e2e/mock/fixtures";
import { erased, org, RECOVERY, serveTenants } from "./tenants-console.browser-harness";

const { page: served, platform } = serveTenants(".cache/tenants-console-erased-test");
let page: Page;
beforeAll(() => { page = served(); });

/**
 * In place of the live event, which reads the list and the open customer again; the app itself reads nothing again on focus.
 * A look at the window joins a reading that is still on its way, and that one has the answer from before: so it looks again.
 */
const readAgain = (seen: () => Promise<void>) => element(async () => {
  await page.evaluate(() => void dispatchEvent(new Event("visibilitychange")));
  await seen();
}).toPass({ timeout: 20_000 });

const GONE = { status: 404, json: { error: { ...failure("tenant_erased").error, details: { erased_at: AT, audit_rows_until: "2029-12-27T15:00:00Z" } } } };

test.each([["chosen", `?sel=${id(5000)}`], ["open by itself", ""]])("a customer erased while its record is %s says so, with the date and the name this window still knows", async (_how, search) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const other = { ...org("ACTIVE"), id: id(5001), name: "Another customer", slug: "another", created_at: "2020-01-01T00:00:00Z" };
  let gone = false, listed = [org("ARCHIVED"), other];
  await page.route("**/api/platform/orgs/*/ops-recovery", route => route.fulfill({ json: RECOVERY }));
  await page.route(`**/api/platform/orgs/${id(5000)}/erase`, route => route.fulfill(gone ? GONE : { json: erased("ARCHIVED") }));
  await page.route(`**/api/platform/orgs/${other.id}/erase`, route => route.fulfill({ json: erased("ACTIVE") }));
  const list = await platform(() => ({ json: listed }), `/platform${search}`);
  list.hold.resolve();
  const record = page.getByRole("complementary", { name: "Synthetic customer", exact: true });
  await element(record.getByRole("button", { name: t("tenants.remove.force", { org: "Synthetic customer" }), exact: true })).toBeVisible();

  const said = async () => {
    await element(record.getByRole("status")).toContainText(t("tenants.erased.done"));
    await element(record.getByRole("status")).toContainText(fmtDateTime(AT));
    await element(record.getByRole("status")).toContainText(t("tenants.auditRows.until", { at: fmtDate("2029-12-27T15:00:00Z") }));
    await element(record.getByRole("alert")).toHaveCount(0);
    await element(record.getByRole("button", { name: t("tenants.remove.force", { org: "Synthetic customer" }), exact: true })).toHaveCount(0);
  };
  gone = true;
  await readAgain(() => element(record.getByRole("status")).toContainText(t("tenants.erased.done"), { timeout: 1_000 }));
  await said();
  listed = [other];
  await readAgain(() => element(page.getByRole("gridcell", { name: "Synthetic customer", exact: true })).toHaveCount(0, { timeout: 1_000 }));
  await said();
  await record.getByRole("button", { name: t("common.closePanel"), exact: true }).click();
  await element(page.getByRole("complementary", { name: /customer/ })).toHaveCount(0);
  await page.getByRole("gridcell", { name: "Another customer", exact: true }).click();
  await element(page.getByRole("complementary", { name: "Another customer", exact: true })).toBeVisible();
}, 60_000);

test("a record that was closed stays closed when its customer is erased later", async () => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const other = { ...org("ACTIVE"), id: id(5001), name: "Another customer", slug: "another", created_at: "2020-01-01T00:00:00Z" };
  let gone = false;
  await page.route("**/api/platform/orgs/*/ops-recovery", route => route.fulfill({ json: RECOVERY }));
  await page.route("**/api/platform/orgs/*/erase", route => route.fulfill(gone ? GONE : { json: erased("ARCHIVED") }));
  const list = await platform(() => ({ json: gone ? [other] : [org("ARCHIVED"), other] }), `/platform?sel=${id(5000)}`);
  list.hold.resolve();
  const record = page.getByRole("complementary", { name: /customer/ });
  await record.getByRole("button", { name: t("common.closePanel"), exact: true }).click();
  await element(record).toHaveCount(0);
  gone = true;
  const answered = page.waitForResponse("**/api/platform/orgs/*/erase", { timeout: 2_000 }).catch(() => undefined);
  await readAgain(() => element(page.getByRole("gridcell", { name: "Synthetic customer", exact: true })).toHaveCount(0, { timeout: 1_000 }));
  await answered;
  await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
  await element(record).toHaveCount(0);
}, 60_000);

test("a cancel pressed after the erasure ran ends in what happened, not in the old record", async () => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const request = { id: id(5002), target_org_id: id(5000), requested_by: id(1), opened_at: AT, approved_by: id(2), cooling_until: AT, cancelled_at: null, erased_at: null };
  let gone = false;
  await page.route("**/api/platform/orgs/*/ops-recovery", route => route.fulfill({ json: RECOVERY }));
  await page.route("**/api/platform/orgs/*/erase", route => route.fulfill(gone ? GONE : { json: { ...erased("ARCHIVED"), request } }));
  await page.route("**/api/v1/auth/passkey/step-up/start", route => route.fulfill({ json: { ceremony_id: id(5003), challenge: { publicKey: {} } } }));
  await page.route("**/api/platform/orgs/*/erase/*/cancel", route => { gone = true; return route.fulfill(GONE); });
  const list = await platform(() => ({ json: [org("ARCHIVED")] }), `/platform?sel=${id(5000)}`);
  list.hold.resolve();
  const record = page.getByRole("complementary", { name: "Synthetic customer", exact: true });
  const cancel = record.getByRole("button", { name: t("tenants.erase.cancel"), exact: true });
  await cancel.click();
  await element(record.getByRole("status")).toContainText(t("tenants.erased.done"));
  await element(cancel).toHaveCount(0);
}, 60_000);

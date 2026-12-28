// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type APIRequestContext, type Browser, type Page } from "@playwright/test";
import { t } from "@console/i18n";
import { PORTS } from "../slot";
import { firstSignIn, go, unique, vendorPage, vendorStepUp } from "../flows";

type Customer = { id: string; name: string; slug: string };

const fixture = (request: APIRequestContext, path: string, data: object) =>
  request.post(`http://127.0.0.1:${PORTS.backend}/__e2e/${path}`, { data });
const record = (page: Page, org: Customer) => page.getByRole("complementary", { name: org.name });
const answered = (page: Page, path: string) =>
  page.waitForResponse((r) => r.request().method() === "POST" && new URL(r.url()).pathname === path);

/** A colleague of ours with their own passkey, signed in. */
export async function secondOperator(browser: Browser, request: APIRequestContext) {
  const made = await fixture(request, "ops-recovery/operator", { name: unique("삭제 승인 운영자") });
  expect(made.ok()).toBe(true);
  return firstSignIn(browser, (await made.json()).otp);
}

export async function archive(vendor: Page, org: Customer) {
  const label = t("tenants.status.archive", { org: org.name });
  await record(vendor, org).getByRole("button", { name: label, exact: true }).click();
  await vendor.getByRole("dialog").getByRole("button", { name: label, exact: true }).click();
  await expect(vendor.getByRole("dialog")).toHaveCount(0);
}

/** Asks for the erasure of an archived customer; answers with the request's id. */
export async function requestErase(vendor: Page, org: Customer) {
  await record(vendor, org).getByRole("button", { name: t("tenants.remove.force", { org: org.name }), exact: true }).click();
  const form = vendor.getByRole("dialog", { name: t("tenants.erase.open"), exact: true });
  await expect(form).toContainText("다른 운영자가 승인한 뒤");
  await expect(form).toContainText("실행 전까지 취소할 수 있으며");
  await form.getByRole("textbox").fill(org.slug);
  const opened = answered(vendor, `/api/platform/orgs/${org.id}/erase`);
  await vendorStepUp(async () => {
    await form.getByRole("button", { name: t("tenants.erase.open"), exact: true }).click();
    await expect(form).toBeHidden();
  });
  const response = await opened;
  expect(response.ok(), await response.text()).toBe(true);
  return (await response.json()) as { id: string; cooling_until: string | null };
}

export async function approveErase(second: Page, org: Customer, id: string) {
  await go(second, `/platform?view=all&sel=${org.id}`);
  const approved = answered(second, `/api/platform/orgs/${org.id}/erase/${id}/approve`);
  await record(second, org).getByRole("button", { name: t("tenants.erase.approve"), exact: true }).click();
  const response = await approved;
  expect(response.ok(), await response.text()).toBe(true);
  return (await response.json()) as { cooling_until: string };
}

/** From a customer in use to no customer: archived, asked for, approved by a colleague, waited out, erased by the worker. */
export async function eraseCustomer(browser: Browser, request: APIRequestContext, name: string, slug: string) {
  const vendor = await vendorPage(browser);
  // Without a second operator the button stays off, and the page asks only when the customer is opened.
  const second = await secondOperator(browser, request);
  await go(vendor, "/platform?view=all");
  const row = vendor.getByRole("row").filter({ hasText: slug });
  await row.click();
  await expect.poll(() => new URL(vendor.url()).searchParams.get("sel")).toBeTruthy();
  const org = { id: new URL(vendor.url()).searchParams.get("sel")!, name, slug };
  await archive(vendor, org);
  const { id } = await requestErase(vendor, org);
  await approveErase(second, org, id);
  expect((await fixture(request, "tenant-erase/elapse", { id })).status()).toBe(204);
  // The worker looks once a minute.
  await expect(row).toHaveCount(0, { timeout: 90_000 });
  await second.context().close();
}

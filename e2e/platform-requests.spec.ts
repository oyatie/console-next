// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { go, unique, vendorPage } from "./flows";
import { accountEntry } from "./shell";
import { openTenantWithSlug } from "./helpers/tenant";
import { apiOf, bearerOf } from "./helpers/api";
import { psql } from "./idle-fixture";

test.beforeAll(() => loadCatalog("ko"));

async function inbox(page: Page, vendor = false) {
  await accountEntry(page).click();
  if (!vendor) await page.getByRole("button", { name: t("cases.guide"), exact: true }).click();
  const name = t(vendor ? "cases.queue" : "cases.title");
  await page.getByRole("button", { name, exact: true }).click();
  const dialog = page.getByRole("dialog", { name });
  await expect(dialog).toBeVisible();
  return dialog;
}

test("an operator can ask Console support, receive a resolution, reopen and suggest a feature", async ({ browser }) => {
  const customer = unique("Request customer");
  const { tenant, slug } = await openTenantWithSlug(browser, "request-customer", customer);
  psql(slug, `INSERT INTO tenant_module_enrollments (org_id, module_key, enabled, change_ref)
    VALUES (current_setting('app.current_org')::uuid, 'notifications', true, 'request-notices')
    ON CONFLICT DO NOTHING;`);
  const token = bearerOf(tenant);
  const vendor = await vendorPage(browser);
  await go(tenant, "/account");
  const mine = await inbox(tenant);
  await mine.getByRole("button", { name: t("cases.create") }).click();
  await mine.locator("textarea").fill("Where do I change the language?");
  await mine.getByRole("button", { name: t("cases.send") }).click();
  await expect(mine.getByText(t("cases.received"))).toBeVisible();
  await expect(mine.getByText("Where do I change the language?")).toBeVisible();

  await go(vendor, "/platform");
  const queue = await inbox(vendor, true);
  const pending = queue.getByRole("article").filter({ hasText: customer });
  await expect(pending).toHaveCount(1);
  await expect(queue.getByText("Where do I change the language?")).toHaveCount(0);
  const ownership = queue.getByLabel(t("cases.ownership"), { exact: true });
  await ownership.selectOption("AVAILABLE");
  await pending.getByRole("button", { name: t("cases.claim") }).click();
  await expect(pending).toHaveCount(0);
  await ownership.selectOption("MINE");
  await expect(pending.getByText(t("cases.handling"))).toBeVisible();
  await pending.getByRole("button", { name: t("cases.release") }).click();
  await expect(pending).toHaveCount(0);
  await queue.getByRole("button", { name: t("cases.clearFilters") }).click();
  await expect(pending.getByText(t("cases.available"))).toBeVisible();
  await pending.getByRole("button", { name: t("cases.claim") }).click();
  await expect(pending.getByText(t("cases.handling"))).toBeVisible();
  await pending.getByRole("button", { name: t("cases.view") }).click();
  await expect(queue.getByText("Where do I change the language?")).toBeVisible();
  await queue.locator("select").selectOption("RESOLVE");
  await queue.locator("textarea").fill("Use the language selector in your account menu.");
  await queue.getByRole("button", { name: t("cases.resolve") }).click();
  await expect(queue.getByText(t("cases.received"))).toBeVisible();
  await expect.poll(token).not.toBe("");
  const response = await apiOf(tenant, token)("/me/notifications?unread=true");
  expect(response.status()).toBe(200);
  const alerts = (await response.json()).items.filter((row: { category: string }) => row.category === "platform.request.update");
  expect(alerts).toHaveLength(1);
  expect(alerts[0].link).toEqual({ type: "screen", screen: "account" });
  expect(JSON.stringify(alerts)).not.toContain("Use the language selector");
  expect(JSON.stringify(alerts)).not.toContain("Where do I change");

  await queue.getByRole("button", { name: t("cases.waiting") }).click();
  await expect(queue.getByText(t("cases.waiting"), { exact: true })).toBeVisible();
  await expect(pending).toHaveCount(0);
  await mine.getByRole("button", { name: t("cases.refresh") }).click();
  await expect(mine.getByText("Use the language selector in your account menu.")).toBeVisible();
  await mine.locator("textarea").fill("Does this also change the language on my phone?");
  await mine.getByRole("button", { name: t("cases.reopen") }).click();
  await expect(mine.getByText("Does this also change the language on my phone?")).toBeVisible();
  await mine.getByRole("button", { name: t("cases.list") }).click();
  await mine.getByRole("button", { name: t("cases.create") }).click();
  await mine.locator("select").selectOption("FEATURE");
  await mine.locator("textarea").fill("Remember the language on each device.");
  await mine.getByRole("button", { name: t("cases.send") }).click();
  await expect(mine.getByText(t("cases.received"))).toBeVisible();
  await queue.getByRole("button", { name: t("cases.refresh") }).click();
  await expect(pending).toHaveCount(2);
  await expect(pending.getByText(t("cases.available"))).toHaveCount(2);
  await pending.first().getByRole("button", { name: t("cases.view") }).click();
  await queue.getByRole("button", { name: t("cases.list") }).click();
  await expect(queue.getByText("Remember the language on each device.")).toBeVisible();
  await expect(queue.getByText("Does this also change the language on my phone?")).toBeVisible();
  const suggestion = queue.getByRole("article").filter({ hasText: "Remember the language on each device." });
  await suggestion.getByRole("button", { name: t("cases.view") }).click();
  await queue.getByLabel(t("cases.decision")).selectOption("IN_REVIEW");
  await queue.locator("textarea").fill("We are reviewing this for shared devices.");
  await queue.getByRole("button", { name: t("cases.reply"), exact: true }).click();
  const review = t("cases.recordedDecision", { decision: t("cases.inReview") });
  await expect(queue.getByText(review)).toBeVisible();
  await mine.getByRole("button", { name: t("cases.refresh") }).click();
  await expect(mine.getByText(review)).toBeVisible();
  await expect(mine.getByLabel(t("cases.decision"))).toHaveCount(0);
  await mine.locator("textarea").fill("Shared devices are the priority.");
  await mine.getByRole("button", { name: t("cases.reply"), exact: true }).click();
  await expect(mine.getByText(t("cases.lastDecision", { decision: t("cases.inReview") }))).toBeVisible();
});

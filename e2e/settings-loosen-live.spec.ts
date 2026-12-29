// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { expectAccessible } from "./a11y";
import { soloTenant } from "./chaos";
import { go, registerEmployee } from "./flows";
import { apiOf, bearerOf } from "./helpers/api";
import { SETUP_DEPARTMENT, setupCompany, startOperations } from "./setup-flows";
test.beforeAll(() => loadCatalog("ko"));

const KEY = "approval.delegation.max_days";
type Saved = { value: number; effective_from: string };

// A company that runs loosens a rule from the settings page itself: its passkey is asked, no date is typed, and the
// change is kept for the earliest moment allowed, a day later. Until then the old value holds.
test("after go-live an administrator loosens a setting with the passkey and gets the earliest start", { tag: ["@regression"] }, async ({ browser }) => {
  const admin = await soloTenant(browser, "loosen", "Loosen Works");
  const api = apiOf(admin, bearerOf(admin));
  await setupCompany(admin, "Loosen Works", "Head office");
  // Without employees nothing is decided for anybody yet, and a loosening would start at once.
  await registerEmployee(admin, { name: "Jamie Sample", number: "LS-0001", unit: SETUP_DEPARTMENT, hired: "2024-03-04" });
  await startOperations(admin);

  await go(admin, "/settings?section=approvals");
  await admin.getByRole("row").filter({ hasText: t(`settingsHub.key.${KEY}`) }).getByRole("button", { name: t("settingsHub.policy.edit"), exact: true }).click();
  const sheet = admin.getByRole("dialog");
  await sheet.getByRole("spinbutton", { name: t("settingsHub.policy.valueLabel") }).fill("60");
  await sheet.getByText(t("reason.settings_change.POLICY_REVIEW"), { exact: true }).click();
  await expectAccessible(admin, "loosen a setting after go-live");
  const answered = admin.waitForResponse((r) => r.request().method() === "POST" && r.url().endsWith(`/api/v1/settings/${KEY}`));
  await sheet.getByRole("button", { name: t("composer.commit", { action: t("settingsHub.policy.noun"), verb: t("composer.verb.change") }) }).click();
  const response = await answered;
  expect(response.status(), await response.text()).toBe(201);
  const saved = await response.json() as Saved;
  const wait = (Date.parse(saved.effective_from) - Date.now()) / 3_600_000;
  expect(wait).toBeGreaterThan(23.9);
  expect(wait).toBeLessThan(24.1);
  await expect(sheet).toBeHidden();
  await expect(admin.getByRole("main")).toContainText(fmtDateTime(saved.effective_from));

  const { items } = await (await api("/settings")).json() as { items: { key: string; value: number; scheduled: Saved[] }[] };
  const setting = items.find((item) => item.key === KEY)!;
  expect(setting.value).toBe(30);
  expect(setting.scheduled).toMatchObject([{ value: 60, effective_from: saved.effective_from }]);
});

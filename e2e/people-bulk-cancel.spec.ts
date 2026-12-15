// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { commitLabel } from "../apps/web/src/ui/composer/actions";
import { expectAccessible } from "./a11y";
import { go, registerEmployee } from "./flows";
import { SETUP_DEPARTMENT, tenantInSetup } from "./setup-flows";

test.beforeAll(() => loadCatalog("ko"));

// Cleaning a roster during migration: in setup, picked people's registrations go at once. After the picks it is two
// clicks, the action and the dialog's one destructive button (it destroys personal data, so it is confirmed once).
test("in setup, three picked people have their registrations cancelled at once and the roster's receipt says so", { tag: ["@first-run", "@hr"] }, async ({ browser }) => {
  const { admin } = await tenantInSetup(browser, "bulkcancel", "Bulk Cancel Example", false, "Bulk Cancel Workplace", "none");
  const picked = ["Cancel First", "Cancel Second", "Cancel Third"];
  for (const [i, name] of [...picked, "Stays Here"].entries()) await registerEmployee(admin, { name, number: `BK-00${i + 1}`, hired: "2024-03-04", unit: SETUP_DEPARTMENT });
  await go(admin, "/people");

  for (const name of picked) await admin.getByRole("row", { name: new RegExp(name) }).locator("label", { has: admin.getByRole("checkbox") }).click();
  await admin.getByRole("button", { name: t("crud.bulkCancel.open", { count: 3 }), exact: true }).click();
  const dialog = admin.getByRole("dialog", { name: t("crud.bulkCancel.title", { count: 3 }), exact: true });
  await expect(dialog).toContainText(t("crud.bulkCancel.consequence", { count: 3 }));
  await expectAccessible(admin, "bulk registration cancel dialog");
  const sent = admin.waitForResponse((r) => new URL(r.url()).pathname === "/api/v1/employees/setup-deletes" && r.request().method() === "POST");
  await dialog.getByRole("button", { name: commitLabel({ kind: "registration", mode: "cancel", count: 3 }), exact: true }).click();
  const answer = await sent;
  expect(answer.status()).toBe(200);
  const { results } = await answer.json() as { results: { ok: boolean }[] };
  expect(results.map((r) => r.ok)).toEqual([true, true, true]);

  await expect(dialog).toBeHidden();
  await expect(admin.getByRole("status").filter({ hasText: t("crud.bulkCancel.done", { ok: 3, refused: 0 }) })).toBeVisible();
  for (const name of picked) await expect(admin.getByRole("row", { name: new RegExp(name) })).toHaveCount(0);
  await expect(admin.getByRole("row", { name: /Stays Here/ })).toHaveCount(1);
  await expectAccessible(admin, "roster after a bulk registration cancel");
});

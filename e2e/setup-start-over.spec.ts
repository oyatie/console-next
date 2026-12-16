// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { expectAccessible } from "./a11y";
import { apiAs } from "./chaos";
import { clickCounter } from "./clicks";
import { go, registerEmployee } from "./flows";
import { EXEC_NAME, SETUP_DEPARTMENT, setupCompany, tenantInSetup } from "./setup-flows";
test.beforeAll(() => loadCatalog("ko"));

const NAME = "Restart";

// Start over during setup: one dialog shows the counts and one destructive button, with nothing to type; the
// dialog closes, the job's standing shows on the setup home until it ends; the job empties the setup (the legal entities,
// workplaces, departments and people go; the account stays), and the same legal entity with the same business
// registration number is entered again from the setup home. Everything from an empty tenant.
test("start over: one dialog, one destructive button, an empty setup, and the same business registration number again", { tag: "@org" }, async ({ browser }) => {
  const { admin } = await tenantInSetup(browser, "startover", NAME);
  const read = apiAs(admin);
  await registerEmployee(admin, { name: EXEC_NAME, unit: SETUP_DEPARTMENT });
  await go(admin, "/");
  const c = clickCounter();
  await c.click(admin.getByRole("button", { name: t("setupStartOver.open"), exact: true }));
  const dialog = admin.getByRole("dialog", { name: t("setupStartOver.title") });
  await expect(dialog).toContainText(t("setupStartOver.people", { count: 1 }));
  await expect(dialog).toContainText(t("setupStartOver.structure", { entities: 1, workplaces: 1, departments: 1 }));
  await expect(dialog.getByRole("listitem")).toHaveCount(3);
  await expect(dialog.locator("p, svg")).toHaveCount(0);
  await expect(dialog.getByRole("textbox")).toHaveCount(0);
  await expect(dialog.locator(".btn--danger")).toHaveCount(1);
  await expectAccessible(admin, "start over dialog");
  await c.click(dialog.getByRole("button", { name: t("setupStartOver.confirm"), exact: true }));
  // The dialog closes; the job's standing shows beside the button, and every read is read again.
  await expect(dialog).toBeHidden();
  await expect(admin.locator("[data-start-over-standing]")).toHaveText(t("setupStartOver.done"), { timeout: 30_000 });
  expect(c.done("start over")).toBeLessThanOrEqual(2);
  await expectAccessible(admin, "start over done");

  const entities = await read<{ items: unknown[] }>("/api/v1/legal-entities");
  expect(entities.items).toHaveLength(0);
  const people = await read<{ items: unknown[] }>("/api/v1/employees");
  expect(people.items).toHaveLength(0);
  // The same legal entity, with the same business registration number, is entered again.
  await setupCompany(admin, NAME);
});

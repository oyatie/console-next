// SPDX-License-Identifier: LicenseRef-Proprietary
import { createHash } from "node:crypto";
import { expect as browserExpect } from "@playwright/test";
import { expect, test } from "vitest";
import { t } from "@console/i18n";
import { PROFILE_FIXTURE, WITH_BANK, selfEditHarness } from "./me-self-harness.playwright";

const h = selfEditHarness("me-self-write");

test("PhoneEditButton rejects masked characters client-side before sending PATCH", async () => {
  let patchBodies: unknown[] = [];
  await h.page.route("**/api/v1/me/profile", (route) => {
    if (route.request().method() === "PATCH") {
      patchBodies.push(route.request().postDataJSON());
      return route.fulfill({ json: { ...PROFILE_FIXTURE, phone_masked: "010-••••-5432" } });
    }
    return route.fulfill({ json: PROFILE_FIXTURE });
  });
  await h.page.route("**/api/v1/users/me", (route) => route.fulfill({ json: { id: "u1" } }));

  await h.open();
  await h.page.getByRole("button", { name: t("account.selfEdit.phoneEdit"), exact: true }).first().click();
  const dialog = h.page.getByRole("dialog", { name: t("account.selfEdit.phoneEditTitle"), exact: true });
  const input = dialog.getByLabel(t("account.selfEdit.phone"));

  for (const maskedCandidate of ["010-••••-4821", "010-●●●●-4821", "010-1234-5678*"]) {
    await input.fill(maskedCandidate);
    await browserExpect(input).toHaveAttribute("aria-invalid", "true");
    await browserExpect(dialog).toContainText(t("account.selfEdit.emergencyPhoneInvalid"));
    await dialog.getByRole("button", { name: t("account.selfEdit.phoneEdit"), exact: true }).click();
    await browserExpect(dialog).toBeVisible();
    expect(patchBodies).toEqual([]);
  }

  await input.fill("010-9876-5432");
  await browserExpect(input).not.toHaveAttribute("aria-invalid", "true");
  await dialog.getByRole("button", { name: t("account.selfEdit.phoneEdit"), exact: true }).click();
  await browserExpect(dialog).toHaveCount(0);
  expect(patchBodies).toEqual([{ phone: "010-9876-5432" }]);
  expect(h.pageErrors).toEqual([]);
});

test("EmergencyContactsButton rejects masked characters client-side before sending PATCH", async () => {
  const patchBodies: unknown[] = [];
  await h.page.route("**/api/v1/me/profile", (route) => {
    if (route.request().method() === "PATCH") {
      patchBodies.push(route.request().postDataJSON());
      return route.fulfill({ json: PROFILE_FIXTURE });
    }
    return route.fulfill({ json: PROFILE_FIXTURE });
  });
  await h.page.route("**/api/v1/users/me", (route) => route.fulfill({ json: { id: "u1" } }));

  await h.open();
  await h.page.getByRole("button", { name: t("account.selfEdit.phoneEdit"), exact: true }).nth(1).click();
  const dialog = h.page.getByRole("dialog", { name: t("account.selfEdit.emergencyEditTitle"), exact: true });
  const phoneInput = dialog.getByLabel(t("account.selfEdit.emergencyPhone"));

  await dialog.getByRole("checkbox", { name: t("account.selfEdit.emergencyNotified") }).check();
  for (const maskedCandidate of ["010-••••-4821", "010-●●●●-4821", "010-1234-5678*"]) {
    await phoneInput.fill(maskedCandidate);
    await phoneInput.blur();
    await browserExpect(phoneInput).toHaveValue(maskedCandidate);
    await browserExpect(phoneInput).toHaveAttribute("aria-invalid", "true");
    await browserExpect(dialog).toContainText(t("account.selfEdit.emergencyPhoneInvalid"));
    await dialog.getByRole("button", { name: t("account.selfEdit.phoneEdit"), exact: true }).click();
    await browserExpect(dialog).toBeVisible();
    expect(patchBodies).toEqual([]);
  }

  await phoneInput.fill("010-2222-3333");
  await browserExpect(phoneInput).not.toHaveAttribute("aria-invalid", "true");
  await dialog.getByRole("button", { name: t("account.selfEdit.phoneEdit"), exact: true }).click();
  await browserExpect(dialog).toHaveCount(0);
  expect(patchBodies).toEqual([{
    emergency_contacts: [{ name: "Minji", relation: "SPOUSE", phone: "+821022223333", contact_notified: true }],
  }]);
  expect(h.pageErrors).toEqual([]);
});

test("the employee reports an account change with a passkey bound to their account, and opens their own number", async () => {
  const starts: unknown[] = [], patches: Record<string, unknown>[] = [];
  await h.page.route("**/api/v1/auth/passkey/step-up/start", (route) => {
    starts.push((route.request().postDataJSON() as { binding: unknown }).binding);
    return route.fulfill({ json: { ceremony_id: "ceremony-1", challenge: { publicKey: {} } } });
  });
  await h.page.route("**/api/v1/me/profile", (route) => {
    patches.push(route.request().postDataJSON() as Record<string, unknown>);
    return route.fulfill({ json: WITH_BANK });
  });
  await h.page.route("**/api/v1/me/profile/reveal", (route) =>
    route.fulfill({ json: { employee_id: "emp-1", field: "BANK_ACCOUNT", value: "3333011234567", display_seconds: 10 } }),
  );
  await h.open("?bank=1");
  await browserExpect(h.page.getByText("Synthetic Bank ••••4567 · Kim Synthetic", { exact: true })).toBeVisible();

  await h.page.getByRole("button", { name: t("account.selfEdit.bankReport"), exact: true }).click();
  await browserExpect.poll(() => patches.length).toBe(1);
  const hash = createHash("sha256").update("BANK_ACCOUNT:REPORT:emp-1").digest("hex");
  expect(starts[0]).toMatchObject({ action_kind: "PII_RECORD", object_id: "emp-1", payload_hash: hash });
  expect(patches[0]).toMatchObject({ bank_account: { report: true, expected_recorded_at: "2026-12-01T00:00:00Z", step_up: { assertion: { ceremony_id: "ceremony-1" } } } });

  await h.page.getByRole("button", { name: t("account.selfEdit.revealLabel", { field: t("account.selfEdit.bankAccount") }), exact: true }).click();
  await browserExpect(h.page.getByText("Synthetic Bank 3333011234567 · Kim Synthetic", { exact: true })).toBeVisible();

  // A new account applies at once: its sheet saves the account, it does not ask for it.
  await h.page.getByRole("button", { name: t("account.selfEdit.phoneEdit"), exact: true }).last().click();
  const sheet = h.page.getByRole("dialog", { name: t("account.selfEdit.bankEditTitle"), exact: true });
  await browserExpect(sheet.getByRole("button", { name: t("account.selfEdit.bankSave"), exact: true })).toBeVisible();
  expect(h.pageErrors).toEqual([]);
});

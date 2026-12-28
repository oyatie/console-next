// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { commitLabel } from "../../apps/web/src/ui/composer/actions";
import { test } from "../locale-fixture";
import { setupConsoleSaeonPeople } from "./people-saeon";
import { generateSaeonRoster, SAEON_HERO_ID } from "./saeon";

test.beforeAll(() => loadCatalog("ko"));

test("HR enters and replaces a salary account naming the version on file, and a second Bank holder confirms the one they saw", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });

  // 1) The holder who enters an account names no earlier version, then the one on file when replacing it, and is
  // never offered its confirmation.
  const entering = await setupConsoleSaeonPeople(page);
  try {
    await page.goto(`/people/${SAEON_HERO_ID}`);
    const sheet = page.getByRole("dialog", { name: t("identifiers.bank.title") });
    // Each field is named by its label and the required mark after it.
    const field = (label: string) => sheet.getByRole("textbox", { name: new RegExp(`^${label}\\s`) });
    const bank = sheet.getByRole("combobox", { name: t("identifiers.bank.bankName"), exact: true });
    const enter = async (open: string, number: string, first: boolean) => {
      await page.getByRole("button", { name: open, exact: true }).click();
      if (first) {
        await bank.fill("Synthetic");
        await page.getByRole("option", { name: "Synthetic Bank", exact: true }).click();
        await field(t("identifiers.bank.holder")).fill("Kim Synthetic");
      }
      // A replacement keeps the bank and the holder: only the number is entered anew.
      await expect(bank).toHaveValue("Synthetic Bank");
      await field(t("identifiers.bank.number")).fill(number);
      await sheet.getByRole("button", { name: commitLabel({ kind: "profile", mode: "save", count: 1 }), exact: true }).click();
      await expect(sheet).toHaveCount(0);
    };
    await enter(t("identifiers.bank.record"), "110-123-456789", true);
    await expect(page.getByText("Synthetic Bank ••••6789", { exact: true })).toBeVisible();
    await enter(t("identifiers.bank.change"), "220-987-654321", false);
    await expect(page.getByText("Synthetic Bank ••••4321", { exact: true })).toBeVisible();
    await expect(page.getByText(t("identifiers.bank.unconfirmed"), { exact: true })).toBeVisible();
    await expect(page.getByRole("button", { name: t("identifiers.bank.secondConfirm"), exact: true })).toHaveCount(0);
    await expect(page.locator("body")).not.toContainText("456789");
    await expect(page.locator("body")).not.toContainText("654321");
    const [first, replaced] = entering.bankWrites;
    expect(entering.bankWrites.map(w => w.kind)).toEqual(["enter", "enter"]);
    expect(first!.expected_recorded_at).toBeNull();
    expect(replaced!.expected_recorded_at).toBe(first!.recorded_at);
    expect(entering.unexpected).toEqual([]);
  } finally {
    entering.release();
  }

  // 2) Another holder confirms the account someone else entered for an employee who does not sign in, naming the
  // version on screen.
  await page.goto("about:blank");
  await page.unrouteAll({ behavior: "ignoreErrors" });
  const second = await setupConsoleSaeonPeople(page, { bankEnteredByOther: true });
  try {
    await page.goto(`/people/${generateSaeonRoster()[1]!.id}`);
    await expect(page.getByText(t("identifiers.bank.unconfirmed"), { exact: true })).toBeVisible();
    await page.getByRole("button", { name: t("identifiers.bank.secondConfirm"), exact: true }).click();
    const sheet = page.getByRole("dialog", { name: t("identifiers.bank.secondConfirm") });
    await expect(sheet).toContainText("Synthetic Bank ••••6789 · Kim Synthetic");
    await sheet.getByRole("button", { name: commitLabel({ kind: "profile", mode: "confirm", count: 1 }), exact: true }).click();
    await expect(sheet).toHaveCount(0);
    await expect(page.getByText(t("identifiers.bank.unconfirmed"), { exact: true })).toHaveCount(0);
    expect(second.bankWrites.map(w => [w.kind, w.expected_recorded_at])).toEqual([["confirm", "2026-12-01T00:00:00.000Z"]]);
    expect(second.unexpected).toEqual([]);
  } finally {
    second.release();
  }
});

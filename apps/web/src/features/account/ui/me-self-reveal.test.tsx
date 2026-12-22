// SPDX-License-Identifier: LicenseRef-Proprietary
import type { QueryClient } from "@tanstack/react-query";
import { expect as browserExpect } from "@playwright/test";
import { expect, test } from "vitest";
import { t } from "@console/i18n";
import { selfEditHarness } from "./me-self-harness.playwright";

const h = selfEditHarness("me-self-reveal");

test("SelfEditableBody renders all 4 rows cleanly without exposing raw bank account inputs", async () => {
  await h.open();
  const list = h.page.getByRole("list", { name: t("account.selfEdit.title") });
  await browserExpect(list).toContainText(t("account.selfEdit.phone"));
  await browserExpect(list).toContainText(t("account.selfEdit.emergency"));
  await browserExpect(list).toContainText(t("account.selfEdit.address"));
  await browserExpect(list).toContainText(t("account.selfEdit.bankAccount"));
  await browserExpect(list).toContainText(t("account.selfEdit.unregistered"));
  await browserExpect(
    h.page.getByRole("button", { name: t("account.selfEdit.revealLabel", { field: t("account.selfEdit.phone") }), exact: true }),
  ).toBeVisible();
  const html = await h.page.locator("#root").innerHTML();
  expect(html).not.toContain("account_number");
  expect(html).not.toContain("bank_name");
  expect(h.pageErrors).toEqual([]);
});

test.each<{
  field: string;
  labelKey: "account.selfEdit.phone" | "account.selfEdit.address" | "account.selfEdit.emergency";
  revealedText: () => string;
  maskedText: () => string;
}>([
  {
    field: "PHONE",
    labelKey: "account.selfEdit.phone",
    revealedText: () => "010-9999-8888",
    maskedText: () => "010-••••-4821",
  },
  {
    field: "ADDRESS",
    labelKey: "account.selfEdit.address",
    revealedText: () => "123 Godeok-ro, Pyeongtaek-si 101-202",
    maskedText: () => "Pyeongtaek Godeok",
  },
  {
    field: "EMERGENCY_CONTACTS",
    labelKey: "account.selfEdit.emergency",
    revealedText: () => `Minji (${t("empCard.relation.SPOUSE")}) · 010-5555-9012`,
    maskedText: () => t("account.selfEdit.registered"),
  },
])("focus-away Escape re-masks revealed $field PII after clicking plaintext", async ({ labelKey, revealedText, maskedText }) => {
  await h.open();
  await h.page.getByRole("button", { name: t("account.selfEdit.revealLabel", { field: t(labelKey) }), exact: true }).click();
  const revealed = revealedText();
  const masked = maskedText();
  const plaintext = h.page.getByText(revealed, { exact: true });
  await browserExpect(plaintext).toBeVisible();
  await browserExpect(h.page.getByRole("timer")).toBeVisible();

  await plaintext.click();
  await browserExpect(h.page.getByRole("button", { name: t("account.selfEdit.hide"), exact: true })).not.toBeFocused();

  await h.page.keyboard.press("Escape");
  await browserExpect(h.page.getByText(revealed, { exact: true })).toHaveCount(0);
  await browserExpect(h.page.getByRole("timer")).toHaveCount(0);
  await browserExpect(h.page.getByText(masked, { exact: true }).first()).toBeVisible();
  expect(h.pageErrors).toEqual([]);
});

test("IME composing Escape keeps revealed PII shown until a non-composing Escape", async () => {
  await h.open();
  await h.page.getByRole("button", { name: t("account.selfEdit.revealLabel", { field: t("account.selfEdit.phone") }), exact: true }).click();
  const plaintext = h.page.getByText("010-9999-8888", { exact: true });
  await browserExpect(plaintext).toBeVisible();
  await plaintext.click();

  for (const init of [{ isComposing: true }, { keyCode: 229 }]) {
    await h.page.evaluate(
      (eventInit) => document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, ...eventInit })),
      init,
    );
    await browserExpect(plaintext).toHaveCount(1);
  }

  await h.page.keyboard.press("Escape");
  await browserExpect(plaintext).toHaveCount(0);
  expect(h.pageErrors).toEqual([]);
});

test("revealed PII re-masks automatically on countdown expiry and is never stored in caches", async () => {
  await h.page.clock.install();
  try {
    await h.open();
    await h.page.getByRole("button", { name: t("account.selfEdit.revealLabel", { field: t("account.selfEdit.phone") }), exact: true }).click();

    const plaintext = h.page.getByText("010-9999-8888", { exact: true });
    await browserExpect(plaintext).toBeVisible();
    await browserExpect(h.page.getByRole("timer")).toHaveText(t("account.selfEdit.revealRemaining", { seconds: 10 }));

    const cacheLeak = await h.page.evaluate(() => {
      const qc = (window as unknown as { testClient: QueryClient }).testClient;
      return {
        mutations: qc.getMutationCache().getAll().length,
        queries: JSON.stringify(qc.getQueryCache().getAll().map((q) => q.state.data)),
      };
    });
    expect(cacheLeak.mutations).toBe(0);
    expect(cacheLeak.queries).not.toContain("010-9999-8888");
    expect(cacheLeak.queries).not.toContain("+821099998888");

    await h.page.clock.fastForward(10_001);
    await browserExpect(plaintext).toHaveCount(0);
    await browserExpect(h.page.getByText("010-••••-4821", { exact: true })).toBeVisible();
    const announcements = await h.page.evaluate(() => (window as unknown as { announcements: string[] }).announcements);
    expect(announcements).toContain(t("empCard.reveal.remasked", { field: t("account.selfEdit.phone") }));
    expect(h.pageErrors).toEqual([]);
  } finally {
    await h.page.clock.resume();
  }
});

test("pathname navigation clears revealed PII state before returning to /account", async () => {
  await h.open();
  await h.page.getByRole("button", { name: t("account.selfEdit.revealLabel", { field: t("account.selfEdit.address") }), exact: true }).click();
  await browserExpect(h.page.getByText("123 Godeok-ro, Pyeongtaek-si 101-202", { exact: true })).toBeVisible();

  await h.page.evaluate(() => (window as unknown as { testNavigate: (to: string) => Promise<void> }).testNavigate("/leave"));
  await browserExpect(h.page.getByTestId("leave-route")).toBeVisible();
  await browserExpect(h.page.getByText("123 Godeok-ro, Pyeongtaek-si 101-202", { exact: true })).toHaveCount(0);

  await h.page.evaluate(() => (window as unknown as { testNavigate: (to: string) => Promise<void> }).testNavigate("/account"));
  await browserExpect(h.page.getByText("Pyeongtaek Godeok", { exact: true })).toBeVisible();
  await browserExpect(h.page.getByText("123 Godeok-ro, Pyeongtaek-si 101-202", { exact: true })).toHaveCount(0);
  await browserExpect(h.page.getByRole("timer")).toHaveCount(0);
  expect(h.pageErrors).toEqual([]);
});

test("unmounting clears revealed PII and tears down document keydown listener cleanly", async () => {
  await h.open();
  await h.page.getByRole("button", { name: t("account.selfEdit.revealLabel", { field: t("account.selfEdit.phone") }), exact: true }).click();
  await browserExpect(h.page.getByText("010-9999-8888", { exact: true })).toBeVisible();

  await h.page.evaluate(() => (window as unknown as { testUnmount: () => void }).testUnmount());
  await browserExpect(h.page.getByText("010-9999-8888", { exact: true })).toHaveCount(0);
  await h.page.keyboard.press("Escape");
  expect(h.pageErrors).toEqual([]);
});

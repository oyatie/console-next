// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect } from "@playwright/test";
import { t } from "@console/i18n";
import { test } from "../locale-fixture";
import { AT, id } from "./fixtures";
import { mockRoute } from "./route";
import { asset, assetId, branch, setup, submit, type S } from "./equipment-fixtures";

test("asset finance estimates, records a cost and reopens the issued quote under separate grants", async ({ page }) => {
  const screen = await setup(page, [
    "served_equipment",
    "equipment_cost_ledger_read",
    "equipment_cost_ledger_write",
    "rental_quote_manage",
  ]);
  const costId = id(8801),
    quoteId = id(8802);
  const lines = [{ code: "RENT", label: "Pricing", amount: 42000 }];
  const computed: S["ComputedRentalQuote"] = {
    effective_residual_value: 100000,
    residual_was_floored: false,
    monthly_total: 42000,
    lines,
  };
  const quote: S["RentalQuoteSummary"] = {
    ...computed,
    id: quoteId,
    branch_id: branch,
    equipment_id: assetId,
    acquisition_value: 120000,
    current_residual_value: 100000,
    cumulative_repair_cost: 1000,
    created_at: AT,
  };
  const entries: S["CostLedgerEntrySummary"][] = [];
  await mockRoute(page, "get", "/api/v1/equipment/{id}", { status: 200, json: asset });
  await mockRoute(page, "get", "/api/v1/financial/equipment/{equipmentId}/cost-ledger", () => ({
    status: 200,
    json: entries,
  }));
  await mockRoute(page, "get", "/api/v1/financial/equipment/{equipmentId}/lifecycle-cost", () => ({
    status: 200,
    json: {
      equipment_id: assetId,
      equipment_no: asset.equipment_no,
      status: "spare",
      acquisition_source: "EXPLICIT" as const,
      maintenance_total_won: 0,
      manual_total_won: entries.length ? 700 : 0,
      purchase_total_won: 0,
      entry_count: entries.length,
      residual_value_won: 100000,
      tco_won: 120000,
      timeline: entries,
    },
  }));
  await mockRoute(page, "post", "/api/v1/financial/rental-quotes/compute", (req) => {
    const d = req.postDataJSON();
    expect(d.config.useful_life_months).toBe(36);
    expect(d.branch_id).toBe(branch);
    return { status: 200, json: computed };
  });
  await mockRoute(page, "post", "/api/v1/financial/equipment/{equipmentId}/cost-ledger/manual", (req) => {
    const d = req.postDataJSON();
    expect(d.amount_won).toBe(700);
    const e: S["CostLedgerEntrySummary"] = {
      id: costId,
      branch_id: branch,
      equipment_id: assetId,
      source: "MANUAL_ADMIN",
      amount_won: 700,
      memo: d.memo,
      residual_before_won: 100000,
      residual_after_won: 99300,
      entry_at: AT,
    };
    entries.push(e);
    return { status: 201, json: e };
  });
  await mockRoute(page, "post", "/api/v1/financial/rental-quotes", (req) => {
    expect(req.postDataJSON().equipment_id).toBe(assetId);
    return { status: 201, json: quote };
  });
  await mockRoute(page, "get", "/api/v1/financial/rental-quotes/{quoteId}", { status: 200, json: quote });
  try {
    await page.goto("/equipment/" + assetId);
    await page.getByRole("button", { name: t("equipment.tab.financial") }).click();
    await page.getByRole("button", { name: t("equipment.command.compute") }).click();
    let form = page.getByRole("dialog");
    await expect(submit(page)).toBeDisabled();
    await form.getByRole("combobox", { name: t("equipment.field.depreciation_method") }).selectOption("STRAIGHT_LINE");
    await form.getByRole("combobox", { name: t("equipment.field.floor_negative_quote_residual") }).selectOption("YES");
    for (const [key, n] of [
      ["acquisition_value_won", "120000"],
      ["current_residual_value_won", "100000"],
      ["cumulative_repair_cost_won", "1000"],
      ["useful_life_months", "36"],
      ["residual_rate_bps", "100"],
      ["declining_balance_rate_bps", "0"],
      ["management_fee_rate_bps", "100"],
      ["profit_rate_bps", "500"],
      ["executive_approval_threshold_won", "1000000"],
    ] as const)
      await form.getByRole("spinbutton", { name: t(`equipment.field.${key}`) }).fill(n);
    await submit(page).click();
    await expect(page.getByText("Pricing", { exact: true })).toBeVisible();
    await page.getByRole("button", { name: t("equipment.command.cost") }).click();
    form = page.getByRole("dialog");
    await form.getByRole("spinbutton", { name: t("equipment.field.amount_won") }).fill("700");
    await form.getByRole("textbox", { name: t("equipment.field.memo") }).fill("Filter");
    await submit(page).click();
    await expect(page.getByText(/Filter/)).toBeVisible();
    await page.getByRole("button", { name: t("equipment.command.quote") }).click();
    await submit(page).click();
    await expect(page.getByRole("textbox", { name: t("equipment.field.quoteId") })).toHaveValue(quoteId);
    expect(screen.unexpected).toEqual([]);
  } finally {
    screen.release();
  }
});

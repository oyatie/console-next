// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect } from "@playwright/test";
import { t } from "@console/i18n";
import { test } from "../locale-fixture";
import { mockRoute } from "./route";
import { AT, id, user } from "./fixtures";
import { setup, submit, type S } from "./equipment-fixtures";
import { branch, work, row, summary } from "./work-order-fixtures";
test("reception creates a classified order from a scoped equipment selection", async ({ page }) => {
  const screen = await setup(page, ["served_work_orders", "work_order_create"], branch);
  const r = row();
  r.status = "RECEIVED";
  r.assignments = [];
  const created: S["WorkOrderDetail"][] = [];
  await mockRoute(page, "get", "/api/v1/work-orders", () => ({
    status: 200,
    json: { items: created, total: created.length, limit: 25, offset: 0 },
  }));
  await mockRoute(page, "get", "/api/v1/work-orders/{workOrderId}", () => ({ status: 200, json: r }));
  await mockRoute(page, "get", "/api/v1/work-order-options", (q) => {
    const kind = new URL(q.url()).searchParams.get("kind");
    return {
      status: 200,
      json: [
        {
          id: kind === "branch" ? branch : r.equipment.id,
          branch_id: branch,
          label: kind === "branch" ? "Dock" : r.equipment.equipment_no,
          management_no: kind === "branch" ? null : r.equipment.management_no,
        },
      ],
    };
  });
  await mockRoute(page, "post", "/api/work-orders", (q) => {
    expect(q.postDataJSON()).toMatchObject({
      branch_id: branch,
      management_no: "350",
      symptom: "Coolant leak",
      maintenance_type: "CORRECTIVE",
      maintenance_cause: "BREAKDOWN",
    });
    r.symptom = "Coolant leak";
    created.push(r);
    return { status: 201, json: summary(r) };
  });
  try {
    await page.goto("/work-orders");
    await page.getByRole("button", { name: t("workOps.create") }).click();
    const d = page.getByRole("dialog");
    await d.getByRole("combobox", { name: t("workOps.branch") }).selectOption(branch);
    await d.getByRole("combobox", { name: t("workOps.asset") }).selectOption(r.equipment.id);
    await d.getByLabel(t("workOps.symptom")).fill("Coolant leak");
    await d.getByLabel(t("workOps.classification")).selectOption("CORRECTIVE");
    await d.getByLabel(t("workOps.cause")).selectOption("BREAKDOWN");
    await submit(page).click();
    await expect(page.getByText("Coolant leak", { exact: true })).toBeVisible();
    expect(screen.unexpected).toEqual([]);
  } finally {
    screen.release();
  }
});
test("work-order reviewer decides a target change and an independently submitted settlement", async ({ page }) => {
  const screen = await setup(
    page,
    ["served_work_orders", "work_order_read_all", "target_manage", "completion_review"],
    branch,
  );
  const r = row();
  r.status = "REPORT_SUBMITTED";
  const cost: S["SettlementSummary"] = {
    id: id(997),
    work_order_id: work,
    branch_id: branch,
    status: "SUBMITTED",
    total_amount_krw: 27000,
    voucher_ref: null,
    note: null,
    lines: [{ id: id(998), kind: "PART", label: "Seal kit", amount_krw: 27000, source_ref: "PART-034", sort_order: 1 }],
    created_by: id(999),
    submitted_by: id(999),
    submitted_at: AT,
    approved_by: null,
    approved_at: null,
    created_at: AT,
    updated_at: AT,
  };
  r.settlement = cost;
  const target = {
    id: id(996),
    reason: "Vendor delivery",
    status: "REQUESTED",
    due_at: AT,
    review_memo: null as string | null,
  };
  await mockRoute(page, "get", "/api/v1/work-orders/{workOrderId}", () => ({ status: 200, json: r }));
  await mockRoute(page, "get", "/api/v1/work-orders/{workOrderId}/settlement", () => ({ status: 200, json: cost }));
  await mockRoute(page, "get", "/api/v1/work-orders/{workOrderId}/related", () => ({
    status: 200,
    json: { targets: [target], outsourcing: [] },
  }));
  await mockRoute(page, "post", "/api/target-change-requests/{requestId}/review", (req) => {
    expect(req.postDataJSON()).toEqual({ decision: "APPROVED", memo: "Vendor confirmed" });
    target.status = "APPROVED";
    target.review_memo = "Vendor confirmed";
    return {
      status: 200,
      json: { id: target.id, branch_id: branch, work_order_id: work, requested_target_due_at: AT, status: "APPROVED" as const },
    };
  });
  await mockRoute(page, "post", "/api/v1/settlements/{settlementId}/review", (req) => {
    expect(req.postDataJSON()).toEqual({ decision: "APPROVED" });
    cost.approved_by = user.id;
    cost.approved_at = AT;
    cost.status = "APPROVED";
    return { status: 200, json: cost };
  });
  try {
    await page.goto("/work-orders/" + work);
    await page.getByRole("button", { name: t("workOps.relations") }).click();
    await expect(page.getByText(/Seal kit/)).toBeVisible();
    await page.getByRole("button", { name: t("workOps.reviewTarget") }).click();
    const d = page.getByRole("dialog");
    await d.getByLabel(t("workOps.chooseTarget")).selectOption(target.id);
    await d.getByLabel(t("workOps.decision")).selectOption("APPROVED");
    await d.getByLabel(t("workOps.comment")).fill("Vendor confirmed");
    await submit(page).click();
    await expect(page.getByText(/Vendor confirmed/)).toBeVisible();
    await page.getByRole("button", { name: t("workOps.reviewSettlement") }).click();
    await d.getByLabel(t("workOps.decision")).selectOption("RETURNED");
    await expect(submit(page)).toBeDisabled();
    await d.getByLabel(t("workOps.decision")).selectOption("APPROVED");
    await submit(page).click();
    await expect(page.getByRole("button", { name: t("workOps.reviewSettlement") })).toHaveCount(0);
    expect(cost.status).toBe("APPROVED");
    expect(screen.unexpected).toEqual([]);
  } finally {
    screen.release();
  }
});

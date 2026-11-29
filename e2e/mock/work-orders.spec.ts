// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect } from "@playwright/test";
import { t } from "@console/i18n";
import { test } from "../locale-fixture";
import { mockRoute } from "./route";
import { id, user } from "./fixtures";
import { setup, submit, type S } from "./equipment-fixtures";
import { branch, work, row, summary } from "./work-order-fixtures";
test("assigned employee opens the register, starts work and submits a report", async ({ page }) => {
  const screen = await setup(page, ["served_work_orders", "work_order_start", "work_report_submit"], branch);
  const r = row();
  await mockRoute(page, "get", "/api/v1/work-orders", {
    status: 200,
    json: { items: [r], total: 1, limit: 25, offset: 0 },
  });
  await mockRoute(page, "get", "/api/v1/work-orders/{workOrderId}", () => ({ status: 200, json: r }));
  await mockRoute(page, "post", "/api/work-orders/{workOrderId}/start", (req) => {
    expect(req.headers()["idempotency-key"]).toBeTruthy();
    r.status = "IN_PROGRESS";
    return { status: 200, json: summary(r) };
  });
  await mockRoute(page, "post", "/api/work-orders/{workOrderId}/report", (req) => {
    expect(req.postDataJSON()).toEqual({
      diagnosis: "Damaged seal",
      action_taken: "Replaced seal",
      result_type: "COMPLETED",
    });
    r.status = "REPORT_SUBMITTED";
    r.diagnosis = "Damaged seal";
    r.action_taken = "Replaced seal";
    return { status: 200, json: summary(r) };
  });
  try {
    await page.goto("/work-orders");
    await page.getByText(r.request_no, { exact: true }).first().dblclick();
    await expect(page).toHaveURL(/work-orders\//);
    await expect(page.getByRole("button", { name: t("workOps.assign"), exact: true })).toHaveCount(0);
    await page.getByRole("button", { name: t("workOps.start"), exact: true }).click();
    await submit(page).click();
    await page.getByRole("button", { name: t("workOps.report"), exact: true }).click();
    const dialog = page.getByRole("dialog");
    await expect(submit(page)).toBeDisabled();
    await dialog.getByLabel(t("workOps.result")).selectOption("COMPLETED");
    await dialog.getByLabel(t("workOps.diagnosis")).fill("Damaged seal");
    await dialog.getByLabel(t("workOps.actionTaken")).fill("Replaced seal");
    await submit(page).click();
    await expect(page.getByText("Replaced seal", { exact: true })).toBeVisible();
    await page.reload();
    await expect(page.getByText("Replaced seal", { exact: true })).toBeVisible();
    expect(screen.unexpected).toEqual([]);
  } finally {
    screen.release();
  }
});
test("work-plan assignee selects an assigned order and requests review", async ({ page }) => {
  const screen = await setup(page, ["served_work_plans", "daily_plan_request"], branch);
  const plan: S["DailyPlanSummary"] = {
    id: id(977),
    branch_id: branch,
    mechanic_id: user.id,
    mechanic_name: "Lee",
    plan_date: "2026-11-30",
    status: "DRAFT",
    items: [{ sort_order: 1, description: "Repair seal", work_order_id: work, request_no: row().request_no }],
  };
  const plans: S["DailyPlanSummary"][] = [];
  await mockRoute(page, "get", "/api/daily-work-plans", () => ({ status: 200, json: { items: plans } }));
  await mockRoute(page, "get", "/api/daily-work-plans/{planId}", () => ({ status: 200, json: plan }));
  await mockRoute(page, "get", "/api/v1/work-order-options", (req) => {
    const k = new URL(req.url()).searchParams.get("kind");
    const [key, label] =
      k === "branch" ? [branch, "East"] : k === "mechanic" ? [user.id, "Lee"] : [work, row().request_no];
    return { status: 200, json: [{ id: key!, branch_id: branch, label: label!, management_no: null }] };
  });
  await mockRoute(page, "post", "/api/daily-work-plans", (req) => {
    expect(req.postDataJSON()).toEqual({
      branch_id: branch,
      mechanic_id: user.id,
      plan_date: "2026-11-30",
      items: [{ work_order_id: work, description: "Repair seal" }],
    });
    plans.push(plan);
    return { status: 201, json: plan };
  });
  await mockRoute(page, "post", "/api/daily-work-plans/{planId}/request-review", () => {
    plan.status = "REQUESTED";
    return { status: 200, json: plan };
  });
  try {
    await page.goto("/work-plans");
    await page.getByRole("button", { name: t("workOps.newPlan") }).click();
    const dialog = page.getByRole("dialog");
    const pick = (k: "branch" | "mechanic" | "order") => dialog.getByRole("combobox", { name: t(`workOps.${k}`) });
    await pick("branch").selectOption(branch);
    await pick("mechanic").selectOption(user.id);
    await dialog.getByLabel(t("workOps.planDate")).fill("2026-11-30");
    await pick("order").selectOption(work);
    await dialog.getByLabel(t("workOps.task")).fill("Repair seal");
    await dialog.getByRole("button", { name: t("workOps.addLine") }).click();
    await submit(page).click();
    await expect(page.getByText(/Repair seal/)).toBeVisible();
    await page.getByRole("button", { name: t("workOps.sendPlan") }).click();
    await submit(page).click();
    await expect(page.getByRole("button", { name: new RegExp(t("workOps.code.REQUESTED")) }).first()).toBeVisible();
    await expect(page.getByRole("button", { name: t("workOps.reviewPlan") })).toHaveCount(0);
    expect(screen.unexpected).toEqual([]);
  } finally {
    screen.release();
  }
});
test("a reviewer decides a submitted daily plan and sees the persisted decision", async ({ page }) => {
  const screen = await setup(page, ["served_work_plans", "daily_plan_review"], branch);
  const plan: S["DailyPlanSummary"] = {
    id: id(977),
    branch_id: branch,
    mechanic_id: id(978),
    mechanic_name: "Park",
    plan_date: "2026-11-30",
    status: "REQUESTED",
    items: [{ sort_order: 1, description: "Check engine" }],
  };
  await mockRoute(page, "get", "/api/daily-work-plans", () => ({ status: 200, json: { items: [plan] } }));
  await mockRoute(page, "get", "/api/daily-work-plans/{planId}", () => ({ status: 200, json: plan }));
  await mockRoute(page, "post", "/api/daily-work-plans/{planId}/review", (r) => {
    expect(r.postDataJSON()).toEqual({ decision: "APPROVED", memo: "Inspected" });
    plan.status = "APPROVED";
    return { status: 200, json: plan };
  });
  try {
    await page.goto("/work-plans");
    await page.getByRole("button", { name: /Park/ }).click();
    await page.getByRole("button", { name: t("workOps.reviewPlan") }).click();
    const d = page.getByRole("dialog");
    await d.getByLabel(t("workOps.decision")).selectOption("APPROVED");
    await d.getByLabel(t("workOps.comment")).fill("Inspected");
    await submit(page).click();
    await expect(page.getByRole("button", { name: new RegExp(t("workOps.code.APPROVED")) })).toBeVisible();
    await expect(page.getByRole("button", { name: t("workOps.confirmPlan") })).toHaveCount(0);
    expect(screen.unexpected).toEqual([]);
  } finally {
    screen.release();
  }
});

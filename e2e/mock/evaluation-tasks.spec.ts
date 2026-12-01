// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import type { components } from "@console/api";
import { expectAxe, fits } from "../a11y";
import { installFaultClock } from "../states/fault-clock";
import { screens } from "../states/registry";
import { authz, failure, id } from "./fixtures";
import { mockRoute } from "./route";
import { mockScreen } from "./screen";

const endpoint = "/api/v1/evaluation/my-tasks";
const url = "/me/evaluations";
const subject: components["schemas"]["EvaluationTaskItem"] = {
  subject_id: id(70), employee_id: id(71), employee_name: "Min Seo", cycle_id: id(72),
  cycle_name: "Winter review", due_date: "2026-12-15", kind: "SELF", review_status: null,
};
test.beforeAll(() => loadCatalog("ko"));

async function mount(page: Page, allowed: boolean) {
  const screen = await mockScreen(page, screens[0], "empty");
  const cap = { feature: "served_evaluation_tasks", permission: "allow" as const, org_wide: true,
    branch_scope: { kind: "all" as const }, scoped: false, source: "enrollment" as const };
  await mockRoute(page, "get", "/api/v1/me/authz", { status: 200, json: { ...authz, capabilities: allowed ? [cap] : [] } });
  return screen;
}

for (const width of [390, 1440]) test(`view the assigned review kind for one subject at ${width}px`, async ({ page }) => {
  const screen = await mount(page, true);
  await page.setViewportSize({ width, height: 900 });
  await mockRoute(page, "get", endpoint, { status: 200, json: { items: [
    subject, { ...subject, kind: "MANAGER", review_status: "DRAFT" },
  ] } });
  try {
    await page.goto(url);
    await page.getByRole("row").filter({ hasText: t("me.evaluation.manager") }).click();
    const pane = page.getByRole("complementary", {name: t("me.evaluation.manager"), exact: true});
    await expect(pane).toContainText(t("me.evaluation.manager"));
    await expect(pane).toContainText(t("me.evaluation.draft"));
    await expect(pane).toContainText(subject.cycle_name);
    await fits(page, url);
    await expectAxe(page, url);
    expect(screen.unexpected).toEqual([]);
  } finally { screen.release(); }
});

test("an unserved evaluation register makes no task request", async ({ page }) => {
  const screen = await mount(page, false);
  let reads = 0;
  await mockRoute(page, "get", endpoint, () => { reads++; return { status: 403, json: failure("forbidden") }; });
  try {
    await page.goto(url);
    await expect(page.getByText(t("denied.capability.served_evaluation_tasks"), { exact: false }).first()).toBeVisible();
    expect(reads).toBe(0);
    expect(screen.unexpected).toEqual([]);
  } finally { screen.release(); }
});

test("an unavailable task list retries and recovers to an empty register", async ({ page }) => {
  const screen = await mount(page, true);
  await installFaultClock(page, req => new URL(req.url()).pathname === endpoint);
  let failed = true;
  await mockRoute(page, "get", endpoint, () => failed ? { status: 503, json: failure("unavailable") } : { status: 200, json: { items: [] } });
  try {
    await page.goto(url);
    const retry = page.getByRole("button", { name: t("common.retry"), exact: true }).first();
    await expect(retry).toBeVisible();
    await expect(page.getByText(t("me.evaluation.empty"))).toHaveCount(0);
    failed = false;
    await retry.click();
    await expect(page.getByText(t("me.evaluation.empty"))).toBeVisible();
    expect(screen.unexpected).toEqual([]);
  } finally { screen.release(); }
});

for (const kind of ["SELF", "MANAGER"] as const) test(`complete the assigned ${kind} review from My evaluations`, async ({ page }) => {
  type S = components["schemas"];
  const screen = await mount(page, true);
  const assigned = { ...subject, kind };
  const at = "2026-11-01T00:00:00Z";
  const row: S["EvaluationSubjectDetail"] = {
    id: subject.subject_id, cycle_id: subject.cycle_id, employee_id: subject.employee_id,
    employee_name: subject.employee_name, org_unit: null, manager_user_id: id(74), state: "IN_REVIEW",
    final_grade: null, rv_code: null, goals: [], reviews: [], calibrated_grade: null,
    calibration_reason: null, calibrated_by: null, calibrated_at: null, finalized_at: null,
  };
  const path = "/api/v1/evaluation/subjects/{subject_id}";
  await mockRoute(page, "get", endpoint, () => ({ status: 200, json: {
    items: row.reviews[0]?.status === "SUBMITTED" ? [] : [assigned],
  } }));
  await mockRoute(page, "get", path, () => ({ status: 200, json: row }));
  await mockRoute(page, "put", "/api/v1/evaluation/subjects/{subject_id}/goals", req => {
    row.goals = req.postDataJSON().goals.map((g: S["EvaluationGoalInput"], i: number) => ({ ...g, id: id(80 + i), sort_order: i }));
    return { status: 200, json: row };
  });
  await mockRoute(page, "put", "/api/v1/evaluation/subjects/{subject_id}/reviews/{kind}", req => {
    expect(req.url()).toContain(`/${row.id}/reviews/${kind.toLowerCase()}`);
    const body = req.postDataJSON() as S["SaveEvaluationReviewRequest"];
    const saved: S["EvaluationReview"] = {
      id: id(75), subject_id: row.id, kind, status: "DRAFT", evaluator_user_id: id(76),
      grade: body.grade ?? null, note: body.note ?? null, submitted_at: null, updated_at: at,
      evidence_links: (body.evidence_links ?? []).map((v, i) => ({ ...v, id: id(77 + i), sort_order: i })),
    };
    row.reviews = [saved];
    return { status: 200, json: saved };
  });
  await mockRoute(page, "post", "/api/v1/evaluation/subjects/{subject_id}/reviews/{kind}/submit", req => {
    expect(req.url()).toContain(`/${row.id}/reviews/${kind.toLowerCase()}/submit`);
    row.reviews[0]!.status = "SUBMITTED";
    return { status: 200, json: row.reviews[0]! };
  });
  try {
    await page.goto(url);
    await page.getByRole("row").filter({ hasText: subject.employee_name }).click();
    await page.getByRole("link", { name: t("evaluation.openReview") }).click();
    if (kind === "MANAGER") {
      await page.getByRole("button", { name: t("evaluation.editGoals") }).click();
      const sheet = page.getByRole("dialog");
      await sheet.getByRole("button", { name: t("evaluation.addGoal") }).click();
      await sheet.getByLabel(t("evaluation.goalName")).fill("Retention");
      await sheet.getByLabel(t("evaluation.target"), { exact: false }).filter({ visible: true }).last().fill("95%");
      await sheet.locator('button[type="submit"]').click();
      await expect(page.getByText("Retention", { exact: false }).first()).toBeVisible();
      await page.getByRole("button", { name: t("evaluation.addEvidence") }).click();
      await page.getByLabel(t("evaluation.reference")).fill("Q4-01");
      await page.getByLabel(t("evaluation.description")).fill("Quarterly results");
    } else {
      await expect(page.getByRole("button", { name: t("evaluation.editGoals") })).toHaveCount(0);
    }
    await page.getByLabel(t("evaluation.grade")).selectOption("A");
    await page.getByRole("button", { name: t("evaluation.saveDraft"), exact: true }).click();
    await expect(page.getByText(t("evaluation.saved"))).toBeVisible();
    await page.getByRole("button", { name: t("evaluation.submit"), exact: true }).click();
    await page.getByRole("dialog").getByRole("button", { name: t("evaluation.submit") }).click();
    await expect(page.getByText(t("evaluation.sent"))).toBeVisible();
    await page.reload();
    await expect(page.getByText(t("evaluation.noAssignment"))).toBeVisible();
    expect(row.reviews[0]?.grade).toBe("A");
    expect(screen.unexpected).toEqual([]);
  } finally { screen.release(); }
});

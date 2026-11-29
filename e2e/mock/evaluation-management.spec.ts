// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type Page } from "@playwright/test";
import type { components } from "@console/api";
import { t } from "@console/i18n";
import { test } from "../locale-fixture";
import { screens } from "../states/registry";
import { AT, authz, failure, id } from "./fixtures";
import { mockRoute } from "./route";
import { mockScreen } from "./screen";

type S = components["schemas"];
const cycleId = id(531);
const url = "/evaluation/cycles/" + cycleId;
const detailPath = "/api/v1/evaluation/cycles/{cycle_id}";
const preflightPath = "/api/v1/evaluation/cycles/{cycle_id}/preflight";
const stages = { DRAFT: "open", OPEN: "start_calibration", CALIBRATION: "finalize", FINALIZED: "archive", ARCHIVED: null } as const;
const subject: S["EvaluationSubjectDetail"] = {
  id: id(532), cycle_id: cycleId, employee_id: id(533), employee_name: "Ari Park", manager_user_id: id(534),
  org_unit: "Quality", state: "ENROLLED", final_grade: null, rv_code: null, calibrated_grade: null,
  calibration_reason: null, calibrated_by: null, calibrated_at: null, finalized_at: null,
  goals: [{ id: id(535), title: "Quality", target_label: "Pass", metric_kind: "KPI", weight_pct: 100, sort_order: 0 }],
  reviews: [{ id: id(536), subject_id: id(532), kind: "MANAGER", status: "SUBMITTED",
    evaluator_user_id: id(534), grade: "B", note: "Met goal", evidence_links: [], submitted_at: AT, updated_at: AT }],
};
async function mount(page: Page, manage: boolean, actor = authz.user_id) {
  const screen = await mockScreen(page, screens[0], "empty");
  const features = ["served_evaluation_cycles", ...(manage ? ["served_evaluation_cycle_create"] : [])];
  await mockRoute(page, "get", "/api/v1/me/authz", { status: 200, json: { ...authz, user_id: actor,
    capabilities: features.map(feature => ({ feature, org_wide: true, scoped: false, permission: "allow" as const, branch_scope: { kind: "all" as const } })) } });
  const cycle: S["EvaluationCycleDetail"] = { id: cycleId, name: "Annual quality review", kind: "REGULAR", period_label: "2030", due_date: "2030-06-12",
    stage: "DRAFT", subjects_total: 0, manager_submitted: 0, self_submitted: 0, calibrated: 0, finalized: 0, created_at: AT,
    opened_at: null, calibration_started_at: null, finalized_at: null, archived_at: null, created_by: id(531), progress_by_unit: [], subjects: [] };
  const person = structuredClone(subject);
  await mockRoute(page, "get", detailPath, () => ({ status: 200, json: cycle }));
  await mockRoute(page, "get", preflightPath, () => ({ status: 200, json: { next_transition: stages[cycle.stage], advisories: [],
    blockers: cycle.stage === "DRAFT" && !cycle.subjects.length ? [{ code: "no_subjects", message: "Enroll a person", subject_id: null }]
      : cycle.stage === "CALIBRATION" && !cycle.calibrated ? [{ code: "subject_not_calibrated", message: "Grade pending", subject_id: person.id }] : [] } }));
  await mockRoute(page, "get", "/api/v1/evaluation/subjects/{subject_id}", () => ({ status: 200, json: person }));
  return { screen, cycle, person };
}

test("enroll, open, calibrate independently, finalize and archive through the record", async ({ page }) => {
  const { screen, cycle, person } = await mount(page, true);
  const keys: string[] = [];
  const advance = (stage: S["EvaluationCycleStage"], key: string | undefined) => {
    expect(key).toBeTruthy(); keys.push(key!); cycle.stage = stage; return { status: 200 as const, json: cycle };
  };
  await mockRoute(page, "get", "/api/v1/evaluation/enrollment-candidates", req => {
    const managers = new URL(req.url()).searchParams.get("managers") === "true";
    return { status: 200, json: [{ id: managers ? person.manager_user_id : person.employee_id, name: managers ? "Min Kim" : person.employee_name, employee_number: managers ? "E1002" : "E1001", org_unit: "Quality" }] };
  });
  await mockRoute(page, "post", "/api/v1/evaluation/subjects", req => {
    expect(req.postDataJSON()).toEqual({ cycle_id: cycleId, employee_id: person.employee_id, manager_user_id: person.manager_user_id });
    keys.push(req.headers()["idempotency-key"]!); cycle.subjects = [person]; cycle.subjects_total = 1;
    return { status: 201, json: person };
  });
  await mockRoute(page, "post", "/api/v1/evaluation/cycles/{cycle_id}/open", r => advance("OPEN", r.headers()["idempotency-key"]));
  await mockRoute(page, "post", "/api/v1/evaluation/cycles/{cycle_id}/start-calibration", r => advance("CALIBRATION", r.headers()["idempotency-key"]));
  await mockRoute(page, "post", "/api/v1/evaluation/subjects/{subject_id}/calibrate", req => {
    expect(req.postDataJSON()).toEqual({ final_grade: "A", reason: "Additional verified evidence" });
    keys.push(req.headers()["idempotency-key"]!); cycle.calibrated = 1;
    person.calibrated_grade = "A"; person.state = "CALIBRATED"; return { status: 200, json: person };
  });
  await mockRoute(page, "post", "/api/v1/evaluation/cycles/{cycle_id}/finalize", r => {
    person.final_grade = "A"; person.rv_code = "RV-1001"; return advance("FINALIZED", r.headers()["idempotency-key"]);
  });
  await mockRoute(page, "post", "/api/v1/evaluation/cycles/{cycle_id}/archive", r => advance("ARCHIVED", r.headers()["idempotency-key"]));
  async function perform(action: S["EvaluationCycleTransition"]) {
    const name = t(`evaluation.action.${action}`);
    await page.getByRole("button", { name, exact: true }).click();
    await page.getByRole("dialog").getByRole("button", { name, exact: true }).click();
  }
  try {
    await page.goto(url);
    await expect(page.getByRole("button", { name: t("evaluation.action.open") })).toBeDisabled();
    await page.getByRole("button", { name: t("evaluation.enroll") }).click();
    const drawer = page.getByRole("dialog");
    for (const [field, name] of [[t("evaluation.pickEmployee"), person.employee_name], [t("evaluation.pickManager"), "Min Kim"]]) {
      await drawer.getByRole("combobox", { name: field! }).fill(name!);
      await page.getByRole("option", { name: new RegExp(name!) }).click();
    }
    await drawer.locator("button[type=submit]").click();
    await expect(page.getByRole("row").filter({ hasText: person.employee_name })).toBeVisible();
    await perform("open"); await perform("start_calibration");
    await expect(page.getByRole("button", { name: t("evaluation.action.finalize") })).toBeDisabled();
    await page.getByRole("row").filter({ hasText: person.employee_name }).click();
    const panel = page.getByRole("complementary", { name: person.employee_name });
    await panel.getByRole("combobox", { name: t("evaluation.grade") }).selectOption("A");
    const record = panel.locator("button[type=submit]");
    await expect(record).toBeDisabled();
    await panel.getByRole("textbox", { name: t("evaluation.reason") }).fill("Additional verified evidence"); await record.click();
    await expect(panel.getByText(t("evaluation.calibrated"), { exact: false })).toBeVisible();
    await panel.getByRole("button", { name: t("common.closePanel") }).click();
    await perform("finalize"); await perform("archive");
    await expect(page.getByText(t("evaluation.stage.ARCHIVED"), { exact: true })).toBeVisible();
    expect(keys.length).toBe(6); expect(new Set(keys).size).toBe(6);
    expect(screen.unexpected).toEqual([]);
  } finally { screen.release(); }
});

for (const manage of [true, false]) test(`reviewer isolation and explicit grade history, management=${manage}`, async ({ page }) => {
  const { screen, cycle, person } = await mount(page, manage, subject.manager_user_id);
  cycle.stage = "CALIBRATION"; cycle.subjects = [person];
  let reads = 0;
  await mockRoute(page, "get", "/api/v1/evaluation/employees/{employee_id}/reviews", req => {
    expect(new URL(req.url()).pathname).toContain(person.employee_id); reads++;
    return { status: 200, json: { items: [{ rv_code: "RV-1003", cycle_id: id(537), cycle_name: "Previous review", period_label: "2029", final_grade: "A" as const, finalized_at: AT, subject_id: id(538) }] } };
  });
  try {
    await page.goto(url);
    await page.getByRole("row").filter({ hasText: person.employee_name }).click();
    const dialog = page.getByRole("complementary", { name: person.employee_name });
    await expect(dialog.getByText(t("evaluation.independent"))).toHaveCount(manage ? 1 : 0);
    await expect(dialog.getByRole("combobox", { name: t("evaluation.grade") })).toHaveCount(0);
    expect(reads).toBe(0); await dialog.getByRole("button", { name: t("evaluation.history") }).click();
    await expect(dialog.getByText(/RV-1003/)).toBeVisible(); expect(reads).toBe(1);
    expect(screen.unexpected).toEqual([]);
  } finally { screen.release(); }
});

test("a refused detail read withholds the subject list and all actions", async ({ page }) => {
  const { screen } = await mount(page, true);
  await mockRoute(page, "get", detailPath, { status: 403, json: failure("forbidden") });
  try {
    await page.goto(url);
    await expect(page.getByRole("heading", { name: t("evaluation.details") })).toBeVisible();
    await expect(page.getByRole("button", { name: t("evaluation.enroll") })).toHaveCount(0);
    expect(screen.unexpected).toEqual([]);
  } finally { screen.release(); }
});

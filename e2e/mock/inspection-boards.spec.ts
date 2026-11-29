// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type Page } from "@playwright/test";
import type { components } from "@console/api";
import { t } from "@console/i18n";
import { todayKst } from "../../apps/web/src/lib/pure/today";
import { fits } from "../a11y";
import { test } from "../locale-fixture";
import { installFaultClock } from "../states/fault-clock";
import { screens } from "../states/registry";
import { AT, authz, failure, id } from "./fixtures";
import { mockRoute } from "./route";
import { mockScreen } from "./screen";

type S = components["schemas"];
const register = "/api/v1/inspections/schedules", assigned = "/api/v1/inspections/my-schedules";
const manager = "served_inspection_schedules", mechanic = "served_inspection_rounds";
const due = todayKst();
const forklift: S["InspectionScheduleSummary"] = {
  id: id(821), branch_id: id(822), equipment_id: id(823), mechanic_id: id(824), mechanic_display_name: "Min Kim",
  cycle: "WEEKLY", interval_days: 7, due_date: due, status: "SCHEDULED", completed_at: null, note: "Planned inspection", site_name: "Depot A",
  management_no: "FLT-180", model: "A18", created_at: AT, updated_at: AT,
};
async function mount(page: Page, capabilities: string[]) {
  const screen = await mockScreen(page, screens[0], "empty");
  await mockRoute(page, "get", "/api/v1/me/authz", { status: 200, json: { ...authz, capabilities: capabilities.map(feature => ({
    feature, org_wide: false, scoped: true, permission: "allow" as const, branch_scope: { kind: "branches" as const, branches: [forklift.branch_id] },
  })) } });
  return screen;
}

test("schedulers find authorized equipment and its branch mechanic, create a schedule, and reopen the persisted row", async ({ page }) => {
  const screen = await mount(page, [manager]);
  const rows: S["InspectionScheduleSummary"][] = [];
  const mechBranches: string[] = [];
  const unchosenBranch = id(825);
  await mockRoute(page, "get", register, () => ({ status: 200, json: { total: rows.length, items: rows, offset: 0, limit: 25 } }));
  await mockRoute(page, "get", "/api/v1/inspections/schedule-options", req => {
    const p = new URL(req.url()).searchParams, equipment = p.get("kind") === "equipment";
    if (!equipment) mechBranches.push(p.get("branch_id")!);
    const query = p.get("q") ?? "";
    const other = { id: id(826), branch_id: unchosenBranch, label: "FLT-017 · Depot G" };
    const target = { id: forklift.equipment_id, branch_id: forklift.branch_id, label: "FLT-180 · Depot A" };
    const options = equipment ? (p.get("offset") === "25" || query.includes("180") ? [target] : [other])
      : p.get("branch_id") === unchosenBranch ? [{ id: id(827), branch_id: unchosenBranch, label: "Ara Kim" }]
      : [{ id: forklift.mechanic_id, branch_id: forklift.branch_id, label: "Min Kim" }];
    return { status: 200, json: { items: options, next_offset: equipment && !query && p.get("offset") !== "25" ? 25 : null } };
  });
  let submissions = 0;
  await mockRoute(page, "post", register, req => {
    expect(req.headers()["idempotency-key"]).toBeTruthy();
    expect(req.postDataJSON()).toEqual({ branch_id: forklift.branch_id, equipment_id: forklift.equipment_id, mechanic_id: forklift.mechanic_id,
      due_date: due, interval_days: 7, cycle: "WEEKLY", note: "Planned inspection" });
    submissions++; rows.push(forklift); return { status: 201, json: forklift };
  });
  try {
    await page.goto("/");
    await page.getByRole("link", { name: t("inspection.title"), exact: true }).first().click();
    await expect(page.getByText(t("inspection.empty"), { exact: true })).toBeVisible();
    await page.getByRole("button", { name: t("inspection.create") }).click();
    const form = page.getByRole("dialog");
    const equipment = form.getByRole("combobox", { name: t("inspection.equipment") });
    const mechanicPick = form.getByRole("combobox", { name: t("inspection.mechanic") });
    await expect(mechanicPick).toBeDisabled();
    const more = form.getByRole("button", { name: t("common.page.next"), exact: true });
    await expect(more).toBeEnabled();
    const pageTwo = page.waitForRequest(r => r.url().includes("schedule-options") && new URL(r.url()).searchParams.get("offset") === "25");
    await more.click(); await pageTwo;
    await equipment.fill("017"); await page.getByRole("option", { name: /FLT-017/ }).click();
    await mechanicPick.fill("Ara"); await page.getByRole("option", { name: /Ara Kim/ }).click();
    await equipment.fill("180"); await page.getByRole("option", { name: /FLT-180/ }).click();
    await expect(mechanicPick).toHaveValue("");
    await mechanicPick.fill("Min"); await page.getByRole("option", { name: /Min Kim/ }).click();
    await form.getByRole("combobox", { name: t("inspection.cycle") }).selectOption("WEEKLY");
    await form.getByRole("spinbutton", { name: t("inspection.interval") }).fill("7");
    await form.getByRole("textbox", { name: t("inspection.note") }).fill("Planned inspection");
    await form.locator("button[type=submit]").click();
    await expect(page.getByRole("row").filter({ hasText: "FLT-180" })).toBeVisible();
    await page.reload(); await page.getByRole("row").filter({ hasText: "FLT-180" }).click();
    await expect(page.getByText("Planned inspection", { exact: true })).toBeVisible();
    expect(mechBranches).toContain(unchosenBranch); expect(mechBranches).toContain(forklift.branch_id);
    expect(submissions).toBe(1); expect(screen.unexpected).toEqual([]);
  } finally { screen.release(); }
});

test("a mechanic records a follow-up on the phone with the actual Korea completion time", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const screen = await mount(page, [mechanic]);
  const row = { ...forklift };
  await mockRoute(page, "get", assigned, req => {
    const params = new URL(req.url()).searchParams;
    expect(params.get("due_start")).toBeTruthy(); expect(params.get("due_end")).toBeTruthy();
    return { status: 200, json: { total: 1, items: [row], offset: 0, limit: 25 } };
  });
  let writes = 0;
  await mockRoute(page, "post", "/api/v1/inspections/schedules/{schedule_id}/rounds", req => {
    expect(new URL(req.url()).pathname).toBe(register + "/" + row.id + "/rounds");
    const body = req.postDataJSON(); expect(body).toEqual({ outcome: "FOLLOW_UP_REQUIRED", findings: "Replace worn brake pad", note: null, completed_at: "2026-11-25T01:15:00.000Z" });
    expect(req.headers()["idempotency-key"]).toBeTruthy();
    row.status = "COMPLETED"; row.completed_at = body.completed_at; writes++;
    const round = { ...body, id: id(828), schedule_id: row.id, equipment_id: row.equipment_id, branch_id: row.branch_id, mechanic_id: row.mechanic_id, completed_by: authz.user_id };
    row.latest_round = round;
    return { status: 201, json: round };
  });
  try {
    await page.goto("/me/inspections");
    await page.getByText(/FLT-180/).first().click();
    await page.getByRole("button", { name: t("inspection.record"), exact: true }).click();
    const form = page.getByRole("dialog");
    await expect(form.locator("button[type=submit]")).toBeDisabled();
    await form.getByRole("combobox", { name: t("inspection.outcome") }).selectOption("FOLLOW_UP_REQUIRED");
    await form.getByRole("textbox", { name: t("inspection.findings") }).fill("Replace worn brake pad");
    await form.locator('input[type="datetime-local"]').fill("2026-11-25T10:15");
    await fits(page, "inspection completion");
    await form.locator("button[type=submit]").click();
    await expect(form).toHaveCount(0);
    await expect(page.getByRole("button", { name: t("inspection.record"), exact: true })).toHaveCount(0);
    await page.reload(); await expect(page.getByText(t("inspection.status.COMPLETED"), { exact: true }).first()).toBeVisible();
    await page.getByText(/FLT-180/).first().click();
    await expect(page.getByText("Replace worn brake pad", { exact: true })).toBeVisible();
    await expect(page.getByText(t("inspection.outcome.FOLLOW_UP_REQUIRED"), { exact: true }).first()).toBeVisible();
    expect(writes).toBe(1); expect(screen.unexpected).toEqual([]);
  } finally { screen.release(); }
});

test("scheduling permission gives no access to another mechanic's worklist", async ({ page }) => {
  const screen = await mount(page, [manager]);
  let reads = 0;
  await mockRoute(page, "get", assigned, () => { reads++; return { status: 403, json: failure("forbidden") }; });
  try {
    await page.goto("/me/inspections");
    await expect(page.getByText(t("denied.capability.served_inspection_rounds"), { exact: false }).first()).toBeVisible();
    expect(reads).toBe(0); expect(screen.unexpected).toEqual([]);
  } finally { screen.release(); }
});

test("the worklist handles a slow read, retries, pages and applies both days of the visible date range", async ({ page }) => {
  const screen = await mount(page, [mechanic]);
  const held = Promise.withResolvers<void>();
  let stage: "held" | "failed" | "ready" = "held";
  await installFaultClock(page, req => new URL(req.url()).pathname === assigned);
  await mockRoute(page, "get", assigned, async req => {
    if (stage === "held") { await held.promise; stage = "failed"; }
    if (stage === "failed") return { status: 503, json: failure("unavailable") };
    const args = new URL(req.url()).searchParams, offset = Number(args.get("offset"));
    return { status: 200, json: { total: 26, offset, limit: 25, items: [{ ...forklift, management_no: offset ? "FLT-200" : "FLT-180" }] } };
  });
  try {
    await page.goto("/me/inspections");
    await expect(page.getByRole("main").locator('[aria-busy="true"]').first()).toBeVisible(); held.resolve();
    const retry = page.getByRole("main").getByRole("button", { name: t("common.retry") }).first();
    await expect(retry).toBeVisible(); stage = "ready"; await retry.click();
    await page.getByRole("button", { name: t("common.page.next"), exact: true }).click();
    await expect(page.getByText(/FLT-200/).first()).toBeVisible();
    const from = page.getByRole("textbox", { name: t("inspection.from") }), through = page.getByRole("textbox", { name: t("inspection.to") });
    await from.fill("2030-03-01"); await from.press("Tab"); await through.fill("2030-03-01"); await through.press("Tab");
    const filtered = page.waitForRequest(req => { const u = new URL(req.url()); return u.pathname === assigned &&
      u.searchParams.get("due_start") === "2030-03-01" && u.searchParams.get("due_end") === "2030-03-02" && u.searchParams.get("offset") === "0"; });
    await page.getByRole("button", { name: t("inspection.apply") }).click(); await filtered;
    expect(screen.unexpected).toEqual([]);
  } finally { held.resolve(); screen.release(); }
});

test("a scheduling manager can read the completed mechanic's findings on the register", async ({ page }) => {
  const screen = await mount(page, [manager]);
  const record = { ...forklift, management_no: null, model: null, equipment_no: "EQ-904", status: "COMPLETED" as const, completed_at: AT, latest_round: {
    id: id(829), schedule_id: forklift.id, equipment_id: forklift.equipment_id, branch_id: forklift.branch_id,
    mechanic_id: forklift.mechanic_id, completed_by: authz.user_id, completed_at: AT, outcome: "FOLLOW_UP_REQUIRED" as const,
    findings: "Replace worn brake pad", note: "Workshop notified",
  } };
  await mockRoute(page, "get", register, { status: 200, json: { items: [record], total: 1, offset: 0, limit: 25 } });
  try {
    await page.goto("/inspections");
    const result = page.getByRole("row").filter({ hasText: "EQ-904" });
    await expect(result).toContainText(t("inspection.outcome.FOLLOW_UP_REQUIRED"));
    await result.click();
    await expect(page.getByText("Replace worn brake pad", { exact: true })).toBeVisible();
    await expect(page.getByText("Workshop notified", { exact: true })).toBeVisible();
    await expect(page.getByRole("button", { name: t("inspection.edit"), exact: true })).toHaveCount(0);
    await expect(page.getByRole("button", { name: t("inspection.cancel"), exact: true })).toHaveCount(0);
    await expect(page.getByRole("button", { name: t("inspection.record"), exact: true })).toHaveCount(0);
    expect(screen.unexpected).toEqual([]);
  } finally { screen.release(); }
});

for (const own of [false, true]) test(`an authoritative refusal closes inspection actions, personal=${own}`, async ({ page }) => {
  const screen = await mount(page, [own ? mechanic : manager]);
  const path = own ? assigned : register;
  await mockRoute(page, "get", path, { status: 403, json: failure("forbidden") });
  try {
    await page.goto(own ? "/me/inspections" : "/inspections");
    await expect(page.getByRole("heading", { name: t("common.denied.title.plain"), exact: true })).toBeVisible();
    await expect(page.getByRole("button", { name: t("inspection.create"), exact: true })).toHaveCount(0);
    await expect(page.getByRole("button", { name: t("inspection.record"), exact: true })).toHaveCount(0);
    expect(screen.unexpected).toEqual([]);
  } finally { screen.release(); }
});

test("a scheduler reloads a conflicting revision, updates a pending schedule and reopens its cancellation history", async ({ page }) => {
  const screen = await mount(page, [manager]);
  const record = { ...forklift };
  const concurrent = "2026-11-28T13:00:00Z";
  const revised = "2026-11-28T14:00:00Z";
  await mockRoute(page, "get", register, req => {
    const history = new URL(req.url()).searchParams.get("include_cancelled") === "true";
    const items = record.status === "CANCELLED" && !history ? [] : [record];
    return { status: 200, json: { total: items.length, items, offset: 0, limit: 25 } };
  });
  await mockRoute(page, "get", "/api/v1/inspections/schedule-options", { status: 200, json: { items: [
    { id: record.mechanic_id, branch_id: record.branch_id, label: "Min Kim" },
  ], next_offset: null } });
  const requests: string[] = [];
  await mockRoute(page, "patch", "/api/v1/inspections/schedules/{schedule_id}", req => {
    const body = req.postDataJSON();
    requests.push(req.headers()["idempotency-key"] ?? "");
    expect(new URL(req.url()).pathname).toBe(register + "/" + record.id);
    expect(body.expected_updated_at).toBe(record.updated_at);
    if (requests.length === 1) {
      record.updated_at = concurrent; record.note = "Independent dispatch update"; return { status: 409, json: failure("conflict") };
    }
    expect(body).toEqual({ expected_updated_at: concurrent, reason: "Weekend coverage", mechanic_id: record.mechanic_id,
      cycle: record.cycle, interval_days: 14, due_date: record.due_date, note: "Independent dispatch update" });
    record.updated_at = revised; record.interval_days = body.interval_days; record.last_change_reason = body.reason;
    return { status: 200, json: record };
  });
  await mockRoute(page, "post", "/api/v1/inspections/schedules/{schedule_id}/cancel", req => {
    const body = req.postDataJSON();
    requests.push(req.headers()["idempotency-key"] ?? "");
    expect(new URL(req.url()).pathname).toBe(register + "/" + record.id + "/cancel");
    expect(body).toEqual({ expected_updated_at: revised, reason: "Equipment retired" });
    record.status = "CANCELLED"; record.last_change_reason = body.reason; record.updated_at = "2026-11-28T15:00:00Z";
    return { status: 200, json: record };
  });
  try {
    await page.goto("/inspections");
    const listRow = page.getByRole("row").filter({ hasText: "FLT-180" });
    await listRow.click();
    const edit = page.getByRole("button", { name: t("inspection.edit"), exact: true });
    const cancel = page.getByRole("button", { name: t("inspection.cancel"), exact: true });
    await edit.click();
    const form = page.getByRole("dialog");
    const reason = form.getByRole("textbox", { name: t("inspection.changeReason") });
    const interval = form.getByRole("spinbutton", { name: t("inspection.interval") });
    const submit = form.locator("button[type=submit]");
    await interval.fill("14"); await expect(submit).toBeDisabled(); await reason.fill("Initial request");
    await submit.click(); await expect(form.getByText(t("inspection.stale"))).toBeVisible(); await expect(submit).toBeDisabled();
    await form.getByRole("button", { name: t("inspection.reload") }).click();
    await expect(form.getByRole("textbox", { name: t("inspection.note") })).toHaveValue("Independent dispatch update");
    await expect(reason).toHaveValue(""); await interval.fill("14"); await reason.fill("Weekend coverage"); await submit.click();
    await expect(form).toHaveCount(0); await page.reload(); await listRow.click();
    await expect(page.getByText("Weekend coverage", { exact: true })).toBeVisible();
    await cancel.click(); await expect(submit).toBeDisabled();
    await form.getByRole("textbox", { name: t("inspection.cancelReason") }).fill("Equipment retired"); await submit.click();
    await expect(form).toHaveCount(0); await expect(listRow).toContainText(t("inspection.status.CANCELLED"));
    await page.reload(); await expect(listRow).toHaveCount(0);
    await page.getByRole("combobox", { name: t("inspection.view") }).selectOption("history"); await listRow.click();
    await expect(page.getByText("Equipment retired", { exact: true })).toBeVisible();
    await expect(edit).toHaveCount(0); await expect(cancel).toHaveCount(0);
    expect(requests.every(Boolean)).toBe(true); expect(new Set(requests).size).toBe(3);
    expect(screen.unexpected).toEqual([]);
  } finally { screen.release(); }
});

test("a cancellation refused after a mechanic completes the schedule reopens the completed record", async ({ page }) => {
  const screen = await mount(page, [manager]);
  const row = { ...forklift };
  await mockRoute(page, "get", register, () => ({ status: 200, json: { total: 1, items: [row], offset: 0, limit: 25 } }));
  let writes = 0;
  await mockRoute(page, "post", "/api/v1/inspections/schedules/{schedule_id}/cancel", () => {
    writes++; row.status = "COMPLETED"; row.completed_at = "2026-11-28T13:00:00Z"; row.updated_at = row.completed_at;
    return { status: 409, json: failure("conflict") };
  });
  try {
    await page.goto("/inspections"); await page.getByRole("row").filter({ hasText: "FLT-180" }).click();
    const cancel = page.getByRole("button", { name: t("inspection.cancel"), exact: true });
    await cancel.click();
    const form = page.getByRole("dialog");
    await form.getByRole("textbox", { name: t("inspection.cancelReason") }).fill("Retired");
    await form.locator("button[type=submit]").click(); await form.getByRole("button", { name: t("inspection.reload") }).click();
    await expect(form).toHaveCount(0); await expect(page.getByText(t("inspection.leftView"))).toBeVisible();
    await expect(cancel).toHaveCount(0); await expect(page.getByRole("row").filter({ hasText: "FLT-180" })).toContainText(t("inspection.status.COMPLETED"));
    expect(writes).toBe(1); expect(screen.unexpected).toEqual([]);
  } finally { screen.release(); }
});

test("mechanics can read their own cancelled assignments and their cancellation reason", async ({ page }) => {
  const screen = await mount(page, [mechanic]);
  await mockRoute(page, "get", assigned, req => {
    const history = new URL(req.url()).searchParams.get("include_cancelled") === "true";
    const items = history ? [{ ...forklift, status: "CANCELLED" as const, last_change_reason: "Unit moved to depot" }] : [];
    return { status: 200, json: { items, total: items.length, offset: 0, limit: 25 } };
  });
  try {
    await page.goto("/me/inspections");
    await expect(page.getByText(t("inspection.noAssigned"))).toBeVisible();
    await page.getByRole("combobox", { name: t("inspection.view") }).selectOption("history");
    await page.getByRole("row").filter({ hasText: "FLT-180" }).click();
    await expect(page.getByText("Unit moved to depot", { exact: true })).toBeVisible();
    for (const key of ["inspection.record", "inspection.cancel", "inspection.edit"] as const)
      await expect(page.getByRole("button", { name: t(key), exact: true })).toHaveCount(0);
    expect(screen.unexpected).toEqual([]);
  } finally { screen.release(); }
});

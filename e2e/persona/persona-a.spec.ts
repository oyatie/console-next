// SPDX-License-Identifier: LicenseRef-Proprietary
import { loadCatalog, t } from "@console/i18n";
import type { Locator } from "@playwright/test";
import { commitLabel } from "../../apps/web/src/ui/composer/actions";
import { grantAccess } from "../access-flows";
import { go, routeReady } from "../flows";
import { apiOf, bearerOf, headcount } from "../helpers/api";
import { chooseWorkbook, confirmImportColumns } from "../helpers/import";
import { many, plain, workbook } from "../helpers/import-layouts";
import { rowsGrid } from "../helpers/import-queue";
import { openTenant } from "../helpers/tenant";
import { SETUP_DEPARTMENT, setupCompany } from "../setup-flows";
import { inlineUnitDetails } from "../structure-flows";
import { expect, test } from "./fixture";
import { approveOrgChangeStep, journey } from "./journey";
import { importRoster } from "./world";

// Persona A, the group payroll and HR admin, on each hot path of the console. Every step is measured (clicks, time to
// the first row, layout shifts) and captured at 1440, 1280 and 390. The release run checks the completed ledger
// after the walk, so an unavailable step stays visible alongside later results (e2e/persona/RUBRIC.md).
// The roster import and the registration cancel need a company in setup, so each opens its own; the rest run on the
// persona world, as proposals and decisions that leave its people, places and grants as they are.

test.beforeAll(() => loadCatalog("ko"));

/** Clicks `target` through the journey when the screen offers it within a few seconds; records it as missing if not. */
async function offered(j: ReturnType<typeof journey>, target: Locator, what: string) {
  if (await expect(target.first()).toBeEnabled({ timeout: 5_000 }).then(() => true, () => false) && await target.first().isVisible()) {
    await j.click(target.first());
    return true;
  }
  j.missing(what);
  return false;
}

test("A imports a roster of 1,000 people into a company in setup", { tag: "@persona" }, async ({ browser }) => {
  const admin = await openTenant(browser, `persona-import-${Date.now().toString(36)}`, "Persona Import Group");
  await setupCompany(admin, "Persona Import", "Import Seoul");
  const api = apiOf(admin, bearerOf(admin));
  const j = journey(admin, "A", "roster-import");
  const rows = many("IM", 1000, [SETUP_DEPARTMENT]).map((r, i) => ({ ...r, name: `Import Person ${String(i + 1).padStart(4, "0")}` }));
  await j.step("choose the file", async () => {
    await j.open("/people/import");
    await chooseWorkbook(admin, "persona-roster-1000.xlsx", await workbook([plain("Roster", rows)]));
  }, null);
  await j.step("preview and columns", async () => {
    await j.click(admin.getByRole("button", { name: t("import.preview"), exact: true }));
    await confirmImportColumns(admin);
  }, null);
  await j.step("dry run", async () => {
    await j.click(admin.getByRole("button", { name: t("import.dryRun"), exact: true }));
  }, rowsGrid(admin).getByRole("row").nth(1));
  await j.step("apply", async () => {
    const apply = admin.getByRole("button", { name: t("import.apply", { insert: 1000, update: 0 }), exact: true });
    const answered = admin.waitForResponse((r) => r.request().method() === "POST" && /\/employees\/import\/[^/]+\/apply$/.test(new URL(r.url()).pathname), { timeout: 300_000 });
    if (!(await offered(j, apply, "apply 1,000 new people in one press"))) return;
    // The apply's own answer first: a reload while it is in flight drops the request, and the apply with it.
    expect([200, 202]).toContain((await answered).status());
    const done = admin.getByRole("heading", { name: t("import.done.title"), exact: true });
    await expect(admin).toHaveURL((url) => url.searchParams.has("run"), { timeout: 60_000 });
    // A large apply runs as a job: the screen follows it, and a reload resumes a progress view a dropped stream left.
    await expect(async () => {
      if (await done.isVisible()) return;
      await admin.reload();
      await expect(done).toBeVisible({ timeout: 10_000 });
    }).toPass({ timeout: 300_000, intervals: [5_000] });
  }, null);
  await j.step("the roster", async () => {
    // Use the receipt's actual return action. The import can unlock more setup
    // destinations on this navigation, and the link must still land on the roster.
    await j.click(admin.getByRole("link", { name: t("import.viewEmployees"), exact: true }));
    await expect(admin).toHaveURL(url => url.pathname === "/people");
    await expect(admin.getByRole("grid", { name: t("people.table"), exact: true }).first()).toBeVisible();
  });
  expect(await headcount(api)).toBe(rows.length);
  await j.done();
});

test("A selects all 1,000 people of a company in setup and cancels their registrations", { tag: "@persona" }, async ({ browser }) => {
  const admin = await openTenant(browser, `persona-cancel-${Date.now().toString(36)}`, "Persona Cancel Group");
  await setupCompany(admin, "Persona Cancel", "Cancel Seoul");
  const token = bearerOf(admin);
  await admin.reload();
  await expect.poll(token).not.toBe("");
  const total = 1000;
  await importRoster(admin, token, Array.from({ length: total }, (_, i) => ({ number: `CN${String(i + 1).padStart(4, "0")}`, name: `Cancel Person ${String(i + 1).padStart(4, "0")}`, unit: SETUP_DEPARTMENT, hired: "2024-03-04" })));
  const j = journey(admin, "A", "bulk-cancel");
  await j.step("the roster at 1,000", async () => {
    await admin.goto("/people");
    await routeReady(admin);
  });
  await j.step("select everyone the filter matches", async () => {
    const grid = admin.getByRole("grid", { name: t("people.table"), exact: true }).filter({ visible: true });
    await j.click(grid.getByRole("row").first().locator("label", { has: admin.getByRole("checkbox") }));
    // With every row loaded the header box already holds everyone; the select-all offer is for a partly loaded list.
    const all = admin.getByRole("button", { name: t("uiLongTable.selection.selectAll", { total, unit: "person" }), exact: true });
    const everyone = admin.getByRole("button", { name: t("crud.bulkCancel.open", { count: total }), exact: true });
    await expect(all.or(everyone).first()).toBeVisible();
    if (!await everyone.isVisible()) await j.click(all);
    await expect(everyone).toBeEnabled();
  }, null);
  await j.step("cancel every registration", async () => {
    if (!(await offered(j, admin.getByRole("button", { name: t("crud.bulkCancel.open", { count: total }), exact: true }), `cancel ${total} picked registrations`))) return;
    const dialog = admin.getByRole("dialog", { name: t("crud.bulkCancel.title", { count: total }), exact: true });
    const submitted = admin.waitForResponse(r => new URL(r.url()).pathname === "/api/v1/employees/setup-deletes" && r.request().method() === "POST");
    await j.click(dialog.getByRole("button", { name: commitLabel({ kind: "registration", mode: "cancel", count: total }), exact: true }));
    const job = await submitted;
    expect(job.status()).toBe(202);
    expect(await job.json()).toMatchObject({ total });
    await expect(dialog).toBeHidden({ timeout: 300_000 });
    await expect(admin.getByRole("status").filter({ hasText: t("crud.bulkCancel.done", { ok: total, refused: 0 }) })).toBeVisible({ timeout: 300_000 });
  }, null);
  await j.done();
});

test("A proposes a new department in another legal entity's workplace for approval", { tag: "@persona" }, async ({ world, as }) => {
  const a = await as("A");
  const unit = world.units.find((u) => u.name === "Gamma Jeju Operations")!;
  const j = journey(a, "A", "org-restructure");
  await j.step("the org chart", () => j.open("/org"), a.getByRole("tree").getByRole("treeitem").first());
  await j.step("propose a department under it", async () => {
    await j.open(`/org?sel=${unit.id}`);
    // The selected unit's panel offers the add; its button names it once whichever surface draws it.
    if (!(await offered(j, a.getByRole("complementary").getByRole("button", { name: t("orgUnit.add.child"), exact: true }), "add a department under the selected one"))) return;
    // The field's name carries its required marker after the label.
    const name = a.getByRole("textbox", { name: new RegExp(`^${t("orgUnit.add.label", { parent: unit.name }).replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}`) });
    if (!(await name.waitFor({ state: "visible", timeout: 5_000 }).then(() => true, () => false))) return j.missing("type the new department's name in place");
    await name.fill("Gamma Jeju Projects A");
    await inlineUnitDetails(a, a);
    const submitted = a.waitForResponse((r) => r.request().method() === "POST" && /\/org-changes\/[^/]+\/(submit|apply)$/.test(new URL(r.url()).pathname));
    await j.press(name, "Enter");
    expect((await submitted).ok()).toBe(true);
  }, null);
  await j.step("the changes in approval", () => j.open("/org/changes"));
  await j.done();
});

test("A reviews the month's payroll run and a payslip", { tag: "@persona" }, async ({ world, as }) => {
  const a = await as("A");
  const run = world.payroll.runs[0];
  const j = journey(a, "A", "payroll-run");
  await j.step("payroll runs", () => j.open("/payroll"));
  if (!run) {
    j.missing(`a payroll run to review (seed: ${world.seeded.join("; ")})`);
    await j.done();
    return;
  }
  const detailRead = a.waitForResponse(r => new URL(r.url()).pathname === `/api/v1/payroll/runs/${run.id}`);
  await j.step("the run and its lines", () => j.open(`/payroll/runs/${run.id}`));
  const answer = await detailRead;
  expect(answer.status()).toBe(200);
  const { run: detail } = await answer.json();
  expect(detail.id).toBe(run.id);
  expect(detail.pay_date).toBeTruthy();
  // A newly created run needs an attendance close before calculation and approval.
  await j.step("review the run's next action", async () => {
    if (detail.status === "CALCULATED") {
      await j.click(a.getByRole("button", { name: t("payroll.run.requestApproval"), exact: true }));
      await expect(a.getByRole("dialog")).toContainText(t("payroll.run.submitSheetConsequence"));
    } else {
      expect(["STAGED", "READY_FOR_REVIEW", "BLOCKED_LEGAL_GATE"]).toContain(detail.status);
      const name = t("payrollRun.cta.closeAttendance");
      await j.click(a.getByRole("button", { name, exact: true }));
      await expect(a.getByRole("dialog", { name }).getByLabel(t("payrollRun.tool.preflight"), { exact: true })).toBeVisible();
    }
    await a.keyboard.press("Escape");
    await expect(a.getByRole("dialog")).toHaveCount(0);
  }, null);
  const person = world.people.find((p) => world.workplaces.find((w) => w.id === p.workplace)?.entity === run.entity)!;
  await j.step("a person's payslip draft", async () => {
    const draft = a.waitForResponse(r => new URL(r.url()).pathname === `/api/v1/payroll/employees/${person.id}/payslip-draft`);
    await j.open(`/payroll/employees/${person.id}?${new URLSearchParams({ period: detail.attribution_month ?? world.month, pay_date: detail.pay_date })}`);
    expect((await draft).status()).toBe(200);
    await expect(a.getByRole("main").first()).toContainText(person.name);
  }, null);

  await j.done();
});

test("A closes the attendance month for one workplace", { tag: "@persona" }, async ({ world, as }) => {
  expect(world.seeded, "attendance data must be ready before testing close").toContain("attendance: reached");
  const a = await as("A");
  const j = journey(a, "A", "attendance-close");
  await j.step("the month grid", () => j.open(`/attendance?month=${world.attendanceMonth}`));
  await j.step("the close board", () => j.open(`/attendance?tab=close&month=${world.attendanceMonth}`));
  await j.step("close Gamma Jeju", async () => {
    const place = world.workplaces.find(w => w.name === "Gamma Jeju")!;
    const picker = a.getByRole("main").getByRole("button", { name: t("attendanceRecords.scope.label") });
    await j.click(picker);
    const read = a.waitForResponse(r => {
      const url = new URL(r.url());
      return url.pathname === "/api/v1/attendance/closes" && url.searchParams.get("branch_id") === place.branch;
    });
    await j.click(a.getByRole("option", { name: /Gamma Jeju/ }));
    expect((await read).status()).toBe(200);
    await j.click(a.getByRole("grid", { name: t("attendance.tab.close") }).getByRole("row", { name: /Gamma Jeju/ }));
    const confirm = a.getByRole("button", { name: t("attendance.close.confirmButton"), exact: true });
    await expect(confirm).toBeEnabled();
    await j.click(confirm);
    const sheet = a.getByRole("dialog", { name: t("attendance.close.confirmButton") });
    await expect(sheet).toContainText(world.attendanceMonth + " · " + place.name);
    await j.click(sheet.getByRole("checkbox").locator("xpath=ancestor::label[1]"));
    const closed = a.waitForResponse(r => r.request().method() === "POST" && new URL(r.url()).pathname === "/api/v1/attendance/closes");
    await j.click(sheet.getByRole("button", { name: commitLabel({ kind: "attendanceClose", mode: "complete" }), exact: true }));
    const receipt = await closed;
    expect(receipt.status()).toBe(201);
    expect(await receipt.json()).toMatchObject({ branch_scope: place.branch, month: world.attendanceMonth + "-01" });
  }, null);
  await j.done();
});

test("A decides an approval routed across the group", { tag: "@persona" }, async ({ world, as }) => {
  const a = await as("A");
  const j = journey(a, "A", "approval-chain");
  await j.step("pending approvals", () => j.open("/approvals?box=pending"));
  const change = world.records.approvals?.find((r) => r.workplace !== world.scopes.B.workplace);
  if (!change) {
    j.missing(`an approval routed to the group admin (seed: ${world.seeded.join("; ")})`);
    await j.done();
    return;
  }
  await j.step("the approval document", () => j.open(`/approvals/org_change:${change.id}`), null);
  await j.step("the change and its next step", () => j.open(`/org/changes/${change.id}`), null);
  await j.step("approve the step", async () => {
    const outcome = await approveOrgChangeStep(a, (l) => j.click(l));
    if (outcome === "not offered") j.missing("approve this step from the change (the group admin holds no step of its route)");
    else if (outcome !== "approved") j.missing(`approve offered, then ${outcome}`);
  }, null);
  await j.done();
});

test("A exports the employee register of one workplace", { tag: "@persona" }, async ({ world, as }) => {
  const a = await as("A");
  const place = world.workplaces.find((w) => w.id === world.scopes.B.workplace)!;
  const j = journey(a, "A", "register-export");
  await j.step("the people list", () => j.open("/people"));
  await j.step("open the register export", async () => {
    await go(a, "/people?export=register", true);
    await expect(a.getByRole("heading", { name: t("empDoc.reg.title") })).toBeVisible();
  }, null);
  await j.step("choose and download", async () => {
    await offered(j, a.getByRole("radiogroup", { name: new RegExp(t("empDoc.reg.site")) }).getByText(place.name), "pick the workplace");
    await offered(j, a.getByRole("radiogroup", { name: new RegExp(t("empDoc.reg.purpose").split(" · ")[0]!) }).getByText(t("roster.export.purpose.AUDIT_RESPONSE"), { exact: true }), "pick the purpose");
    await offered(j, a.getByText(t("empDoc.reg.privacy.all"), { exact: true }), "pick how personal data is shown");
    const file = a.waitForEvent("download", { timeout: 30_000 }).catch(() => null);
    if (await offered(j, a.getByRole("button", { name: t("empDoc.reg.commit"), exact: true }), "download the register")) {
      expect((await file)?.suggestedFilename() ?? "", "a register file was downloaded").toMatch(/\.(csv|xlsx)$/);
    }
  }, null);
  await j.done();
});

test("A grants a colleague oversight of one workplace", { tag: "@persona" }, async ({ world, as }) => {
  const a = await as("A");
  // The world's account holder that holds no grant: the first person of the group's head workplace.
  const colleague = world.people.find((p) => p.workplace === world.workplaces.find((w) => w.name === "Alpha Seoul")!.id)!;
  const j = journey(a, "A", "access-grants");
  await j.step("who holds what", () => j.open("/access/grants"));
  await j.step("grant oversight over Gamma Jeju", async () => {
    // The grant sheet's own clicks are access-roles.spec's subject; here the step is timed and captured whole.
    await grantAccess(a, colleague.name, "oversight", /Gamma Jeju/).catch(() => j.missing(`grant ${colleague.name} a role over one workplace`));
  }, null);
  await j.done();
});

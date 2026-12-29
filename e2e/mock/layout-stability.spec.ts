// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import type { components } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { fmtMonth } from "@console/i18n/format";
import { fits } from "../a11y";
import { clearShifts, expectStable, recordShifts } from "../stability";
import { screens } from "../states/registry";
import { attendanceBoardScreens } from "../states/attendance";
import { payrollScreens } from "../states/payroll";
import { lifecycleSheetScreens } from "../states/lifecycle-sheets";
import { openGradeFix } from "../helpers/grade-fix";
import { commitLabel } from "../../apps/web/src/ui/composer/actions";
import { advanceUntil, freezeClock } from "./clock";
import { AT, failure, id, modules as moduleFixtures, screenAccess, structure, user } from "./fixtures";
import { previewData } from "./onboarding";
import { mockRoute } from "./route";
import { mockScreen } from "./screen";
import { mockPeopleImport } from "./people-import";
import { mockLifecycleSheets, moveDetail } from "./lifecycle-sheets";
import { attendancePerson } from "./attendance-board";
import { saeonPayGroups, saeonPayrollRates, saeonPayrollRunDetail } from "./saeon";
import { draft, mockEmployeePay } from "./employee-pay";

test.beforeAll(() => loadCatalog("ko"));
test.beforeEach(async ({ page }) => {
  await page.addInitScript(recordShifts);
  await page.clock.setFixedTime(new Date(AT));
});
test.afterEach(async ({ page }, info) => {
  if (info.status !== info.expectedStatus) return;
  for (const theme of ["light", "dark"]) {
    await page.evaluate(value => { document.documentElement.dataset.theme = value; }, theme);
    await fits(page, `${info.title} ${theme}`);
    await page.screenshot({ path: info.outputPath(`${theme}.png`), fullPage: true });
  }
});

for (const width of [1440, 390]) {
  test(`go-live: accepting terms leaves a compact resolved row at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const fixture = await mockScreen(page, screens[0], "empty");
    const held = Promise.withResolvers<void>();
    await mockRoute(page, "get", "/api/v1/users/me", { status: 200, json: { ...user, is_tenant_ops: true, tenant: { name: "검증 회사", phase: "SETUP", go_live_at: null } } });
    await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: { ...screenAccess("/setup/go-live", "SETUP"), is_ops: true } });
    const preview = previewData("ready");
    preview.blockers = [{ code: "terms_not_accepted", count: null, remedy: "accept_terms", records: [] }];
    let accepted = false;
    await mockRoute(page, "get", "/api/v1/onboarding/go-live/preview", () => ({ status: 200, json: { ...preview, blockers: accepted ? [] : preview.blockers } }));
    await page.route("**/api/v1/onboarding/terms", route => {
      if (route.request().method() !== "POST") return route.fallback();
      accepted = true;
      return route.fulfill({ status: 204 });
    });
    await mockRoute(page, "get", "/api/v1/onboarding/terms", async () => {
      await held.promise;
      const terms = { version: "2026-10-01", sha256: "a".repeat(64), body: t("setup.terms.title").repeat(500) };
      return { status: 200, json: { ...terms, privacy: { ...terms, policy_url: "https://example.test/privacy", review_pending: false } } };
    });
    try {
      await page.goto("/setup/go-live");
      const start = page.getByRole("button", { name: t("setup.golive.start"), exact: true });
      await expect(start).toBeVisible();
      await page.getByRole("button", { name: t("setup.terms.read"), exact: true }).click();
      await page.evaluate(() => document.fonts.ready);
      const warning = page.getByRole("heading", { name: t("setup.golive.warnings"), exact: true });
      await expect(warning).toBeVisible();
      const before = await warning.boundingBox();
      await page.evaluate(clearShifts);
      held.resolve();
      await expect(page.getByRole("button", { name: t("setup.terms.accept"), exact: true })).toBeAttached();
      expect(await warning.boundingBox()).toEqual(before);
      await expectStable(page, "go-live terms read");
      await page.evaluate(clearShifts);
      await page.getByRole("button", { name: t("setup.terms.accept"), exact: true }).click();
      await expect(page.getByRole("main")).toContainText(t("setup.golive.resolved"));
      // The resolved row says what is now true, never the problem it had.
      const resolved = page.locator('[data-blocker-row="terms_not_accepted"]');
      await expect(resolved).toContainText(t("setup.golive.cleared.terms_not_accepted"));
      await expect(resolved).not.toContainText(t("setup.golive.item.terms_not_accepted"));
      await expectStable(page, "go-live resolved terms");
      expect(fixture.unexpected).toEqual([]);
    } finally { held.resolve(); fixture.release(); }
  });

  test(`attendance: long-record preview draws before evidence controls at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const screen = attendanceBoardScreens[1];
    const fixture = await mockScreen(page, screen, "populated");
    const held = Promise.withResolvers<void>();
    await mockRoute(page, "post", "/api/v1/attendance/entries/preview", async () => {
      await held.promise;
      return { status: 200, json: {
        cells: [{ employee_id: id(100), work_date: "2026-10-04", status: "REFUSED" as const, code: "span_too_long", long_span_minutes: 960 }],
        ok: 0, unchanged: 0, refused: 1, conflicts: 0, closes: { blocking: 0, decision: 0, info: 0 }, opens: { blocking: 0, decision: 0, info: 0 },
      } };
    });
    try {
      await page.goto(`${screen.path}&detail=true`);
      await page.getByRole("textbox", { name: t("attendanceRecords.detail.inputFor", { name: attendancePerson.name }) }).fill("5-23");
      await page.getByRole("button", { name: t("attendanceRecords.toolbar.save"), exact: true }).click();
      const title = t("attendanceRecords.save.title", { count: 1 });
      const dock = page.getByRole("complementary", { name: title }).or(page.getByRole("dialog", { name: title }));
      await expect(dock).toBeVisible();
      await expect(dock.getByRole("radio")).toHaveCount(0);
      await page.evaluate(clearShifts);
      held.resolve();
      await expect(dock.getByRole("checkbox")).toBeVisible();
      await expect(dock.getByRole("radio").first()).toBeVisible();
      await expectStable(page, "long-record preview");
      expect(fixture.unexpected).toEqual([]);
    } finally { held.resolve(); fixture.release(); }
  });

  // From the desktop width the registration is a page of its own, so the sheet's widest is just under it.
  const sheetWidth = Math.min(width, 1000);
  test(`people: the registration sheet opens and closes over the roster without moving its status bar at ${sheetWidth}px`, async ({ page }) => {
    await page.setViewportSize({ width: sheetWidth, height: 900 });
    const fixture = await mockScreen(page, screens[1], "populated");
    await mockLifecycleSheets(page, lifecycleSheetScreens[0]);
    await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: { account_id: user.id, is_ops: true, phase: "OPERATING", as_of: AT, entries: [] } });
    try {
      await page.goto("/people");
      const roster = page.getByRole("main").getByRole("grid", { name: "직원", exact: true });
      await expect(roster).toBeVisible();
      await page.evaluate(() => document.fonts.ready);
      // The roster stays the same element throughout: a remount would draw it again (and its status bar with it), which a
      // shift score counts as appearing, not moving.
      await roster.evaluate(grid => grid.setAttribute("data-kept", "1"));
      const kept = page.getByRole("main").locator('[role="grid"][data-kept="1"]');
      await page.evaluate(clearShifts);
      await page.getByRole("main").getByRole("link", { name: t("people.register") }).first().click();
      const sheet = page.getByRole("dialog", { name: t("register.title"), exact: true });
      await expect(sheet).toBeVisible();
      await expect(kept).toHaveCount(1);
      await expectStable(page, "registration sheet over the roster");
      await sheet.getByRole("button", { name: t("uiSheet.close"), exact: true }).click();
      await expect(sheet).toHaveCount(0);
      await expect(roster).toBeVisible();
      await expect(kept).toHaveCount(1);
      await expectStable(page, "roster after the registration sheet");
      expect(fixture.unexpected).toEqual([]);
    } finally { fixture.release(); }
  });

  test(`import: a sheet's mapping lands without moving the sheets above which it was made at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const fixture = await mockPeopleImport(page, "empty");
    const name = "Synthetic staff";
    const held = Promise.withResolvers<void>();
    const headers = ["Badge", "Worker", "Start", "Team", "Role", "Birth", "Status", "Leave", "Return", "Number"];
    const targets = ["employee_number", "name", "hire_date", "org_unit", "position", "birth_date", "status", "leave_type", "leave_start", "rrn"];
    let requests = 0;
    await mockRoute(page, "post", "/api/v1/employees/import/preview", async () => {
      const mapped = ++requests > 1;
      if (mapped) await held.promise;
      const letters = headers.map((_, i) => String.fromCharCode(65 + i));
      return { status: 200, json: {
        run_id: id(mapped ? 4002 : 4001), entity_type: "employee_hr", source_filename: "synthetic.csv", source_sha256: "a".repeat(64),
        input_rows: 3, candidate_rows: mapped ? 3 : 0, preserved_rows: 0, sealed_identities: 0,
        columns: mapped ? headers.map((h, i) => ({ column: letters[i], source_header: h, normalized_header: h.toLowerCase(), target: targets[i], classification: "canonical" as const, preview_allowed: true, hidden: false })) : [],
        sample_rows: mapped ? [1, 2, 3].map(row => ({ source_sheet: name, source_row: row + 1, row_status: "CANDIDATE" as const, values: Object.fromEntries(headers.map(h => [h.toLowerCase(), `${h} ${row}`])) })) : [],
        mapping_profile: {}, sheets_needing_mapping: mapped ? 0 : 1, available_targets: targets,
        sheets: [{ name, status: mapped ? "mapped" as const : "needs_mapping" as const, needs_confirmation: !mapped, rows: 3, header_row: 1,
          columns: headers.map((label, i) => ({ column: letters[i]!, label, target: targets[i], source: "catalog" as const })),
          header_candidates: [{ row: 1, cells: headers.map((label, i) => ({ column: letters[i]!, label })) }] }],
      } satisfies components["schemas"]["EmployeeImportPreviewResponse"] };
    });
    try {
      await page.goto("/people/import");
      const chooser = page.waitForEvent("filechooser");
      await page.getByRole("button", { name: t("uiFileDrop.pick"), exact: true }).click();
      await (await chooser).setFiles({ name: "synthetic.csv", mimeType: "text/csv", buffer: Buffer.from(`${headers.join(",")}\r\n`) });
      await page.getByRole("button", { name: t("import.preview"), exact: true }).click();
      const sheet = page.getByRole("region", { name: t("importSheet.sheet", { name }), exact: true });
      const map = sheet.getByRole("button", { name: t("importSheet.map", { name }), exact: true });
      if (await map.getAttribute("aria-expanded") === "false") await map.click();
      // Where the sheets sit under the page's title, so a scroll the result asks for does not count as a move.
      const sheets = () => page.locator("#import-sheets").evaluate(el => {
        const r = el.getBoundingClientRect();
        return { x: r.x, y: r.y - document.getElementById("import-title")!.getBoundingClientRect().y, width: r.width };
      });
      await page.evaluate(() => document.fonts.ready);
      const before = await sheets();
      await sheet.getByRole("button", { name: t("importSheet.map.save", { name }), exact: true }).click();
      held.resolve();
      await expect(sheet.getByRole("button", { name: t("importSheet.remap", { name }), exact: true })).toBeVisible();
      await expect(page.getByRole("table", { name: t("import.samples"), exact: true })).toBeVisible();
      expect(await sheets()).toEqual(before);
      expect(fixture.unexpected).toEqual([]);
    } finally { held.resolve(); fixture.release(); }
  });

  test(`payroll run: the pay group's name lands without moving the head's actions at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const fixture = await mockScreen(page, payrollScreens[0], "populated");
    const detail = saeonPayrollRunDetail({ offset: 0, limit: 50 });
    const held = Promise.withResolvers<void>();
    const access = ["/payroll/runs/" + detail.run.id, "/people", "/org"].map(path => screenAccess(path));
    await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: { ...access[0]!, entries: access.flatMap(a => a.entries) } });
    await mockRoute(page, "get", "/api/v1/onboarding/modules", { status: 200, json: [...moduleFixtures.ready, { key: "payroll", ready: true, unblock: null }] });
    await mockRoute(page, "get", "/api/v1/payroll/reference/rates", { status: 200, json: saeonPayrollRates() });
    await mockRoute(page, "get", "/api/v1/payroll/runs/{id}", request => {
      const query = new URL(request.url()).searchParams;
      return { status: 200, json: saeonPayrollRunDetail({ offset: Number(query.get("offset") ?? 0), limit: Number(query.get("limit") ?? 50) }) };
    });
    await mockRoute(page, "get", "/api/v1/payroll/pay-groups", async () => {
      await held.promise;
      return { status: 200, json: saeonPayGroups() };
    });
    try {
      const read = page.waitForResponse(r => new URL(r.url()).pathname === `/api/v1/payroll/runs/${detail.run.id}`);
      await page.goto(`/payroll/runs/${detail.run.id}`);
      const root = page.locator('[data-pattern="register-totals"]');
      await expect(root.getByRole("heading", { level: 1 })).toHaveText(t("payroll.title"));
      // The run is read; only the pay groups' names are still out.
      await read;
      await page.evaluate(() => document.fonts.ready);
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      await page.evaluate(clearShifts);
      held.resolve();
      const action = root.getByRole("button", { name: t("payroll.run.requestApproval"), exact: true });
      await expect(action).toBeVisible();
      await expect(root).toContainText(fmtMonth("2026-10"));
      // The names have landed in the head before its stability is judged.
      const group = saeonPayGroups().items.find(g => g.id === detail.run.pay_group_id)!;
      await expect(root).toContainText(group.name);
      await expectStable(page, "payroll run head");
      expect(fixture.unexpected).toEqual([]);
    } finally { held.resolve(); fixture.release(); }
  });

  test(`employee pay: a draft asked for without a pay date says why below the controls, not above them at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const fixture = await mockScreen(page, payrollScreens[0], "populated");
    await mockEmployeePay(page, "populated", Promise.resolve());
    try {
      await page.goto(`/payroll/employees/${draft.employee_id}`);
      const form = page.getByRole("form", { name: t("payroll.employee.preview"), exact: true });
      const ask = form.getByRole("button", { name: t("payroll.employee.preview"), exact: true });
      await expect(ask).toBeVisible();
      await page.evaluate(() => document.fonts.ready);
      const before = await Promise.all([ask.boundingBox(), form.getByRole("textbox").first().boundingBox()]);
      await page.evaluate(clearShifts);
      await ask.click();
      await expect(page.getByRole("alert")).toContainText(t("payroll.setup.day"));
      expect(await Promise.all([ask.boundingBox(), form.getByRole("textbox").first().boundingBox()])).toEqual(before);
      await expectStable(page, "employee pay refusal");
      expect(fixture.unexpected).toEqual([]);
    } finally { fixture.release(); }
  });

  test(`org: structure loads without moving toolbar controls at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const fixture = await mockScreen(page, screens[2], "populated");
    const held = Promise.withResolvers<void>();
    const phase = Promise.withResolvers<void>();
    await page.route("**/api/v1/onboarding/checklist", async route => {
      await phase.promise;
      await route.fallback();
    });
    await mockRoute(page, "get", "/api/v1/org-structure", async () => {
      await held.promise;
      return { status: 200, json: structure(3) };
    });
    await freezeClock(page);
    try {
      await page.goto("/org");
      const main = page.getByRole("main");
      await advanceUntil(page, main.locator("[data-phase-pending]").waitFor({ state: "attached" }));
      await expect(main.locator("[data-phase-pending]")).toHaveAttribute("inert", "");
      await expect(main.getByRole("heading", { level: 1 })).toHaveCount(0);
      await expect(main.getByRole("button")).toHaveCount(0);
      phase.resolve();
      await page.clock.resume();
      const collapse = page.getByRole("button", { name: t("structure.collapseAll"), exact: true });
      await expect(collapse).toBeVisible();
      await expect(page.getByRole("main")).toContainText(t("structure.phase.operatingChip"));
      await page.evaluate(() => document.fonts.ready);
      const before = await collapse.boundingBox();
      await expectStable(page, "org phase reveal from navigation");
      await page.evaluate(clearShifts);
      held.resolve();
      await expect(page.getByRole("tree")).toBeVisible();
      expect(await collapse.boundingBox()).toEqual(before);
      await expectStable(page, "org structure");
      expect(fixture.unexpected).toEqual([]);
    } finally { phase.resolve(); held.resolve(); fixture.release(); }
  });

  test(`attendance: late phase keeps tabs in place at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const fixture = await mockScreen(page, attendanceBoardScreens[0], "populated");
    const held = Promise.withResolvers<void>();
    await mockRoute(page, "get", "/api/v1/org-structure", async () => {
      await held.promise;
      return { status: 200, json: structure(3) };
    });
    try {
      await page.goto(attendanceBoardScreens[0].path);
      const tab = page.getByRole("link", { name: t("attendance.tab.month"), exact: true });
      await expect(tab).toBeVisible();
      await expect(page.getByRole("main")).toContainText(t("attendance.phase.operating"));
      await page.evaluate(() => document.fonts.ready);
      const before = await tab.boundingBox();
      await page.evaluate(clearShifts);
      held.resolve();
      await expect(page.getByRole("main")).toContainText(t("attendance.phase.operating"));
      expect(await tab.boundingBox()).toEqual(before);
      await expectStable(page, "attendance phase");
      expect(fixture.unexpected).toEqual([]);
    } finally { held.resolve(); fixture.release(); }
  });

  test(`renewal: the fixed-term rule lands with the sheet, not under its presets at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const fixture = await mockScreen(page, lifecycleSheetScreens[0], "populated");
    const held = Promise.withResolvers<void>();
    const requested = Promise.withResolvers<void>();
    // The record's employment facts do not say CONTRACT yet (a type change just corrected): the act's prefetch skips the
    // fixed-term read, so the renewal sheet opens on its own read of it.
    await mockRoute(page, "get", "/api/v1/employees/{id}", { status: 200, json: { ...moveDetail,
      employee: { ...moveDetail.employee, employment_type: "CONTRACT", contract_end_date: "2026-11-30" },
      allowed_events: [{ event_type: "CONTRACT_RENEWAL", required_signoffs: [] }] } });
    await mockRoute(page, "get", "/api/v1/employees/{id}/fixed-term", async () => {
      requested.resolve();
      await held.promise;
      return { status: 200, json: { applies: true, cumulative_days: 600, two_year_date: "2027-03-31", basis: "CONTRACT_HISTORY" as const, rule: null, available_exceptions: [] } };
    });
    try {
      await page.goto(`/people/${id(4000)}?act=CONTRACT_RENEWAL`);
      const sheet = page.getByRole("dialog");
      await expect(sheet).toBeVisible();
      await requested.promise;
      await page.evaluate(() => document.fonts.ready);
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      await page.evaluate(clearShifts);
      held.resolve();
      await expect(sheet.getByRole("group", { name: t("lifecycle.renewal.periods"), exact: true })).toBeVisible();
      await expectStable(page, "renewal fixed-term rule");
      expect(fixture.unexpected).toEqual([]);
    } finally { held.resolve(); fixture.release(); }
  });

  test(`renewal: a failing fixed-term read opens the sheet at its first failure, not after its retries at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const fixture = await mockScreen(page, lifecycleSheetScreens[0], "populated");
    const held = Promise.withResolvers<void>();
    let reads = 0;
    await mockRoute(page, "get", "/api/v1/employees/{id}", { status: 200, json: { ...moveDetail,
      employee: { ...moveDetail.employee, employment_type: "CONTRACT", contract_end_date: "2026-11-30" },
      allowed_events: [{ event_type: "CONTRACT_RENEWAL", required_signoffs: [] }] } });
    // The first read fails; its retries never answer, so the sheet shows only if it stops waiting at that failure.
    await page.route(url => url.pathname.endsWith("/fixed-term"), async route => {
      if (++reads > 1) await held.promise;
      await route.fulfill({ status: 503, json: failure("service_unavailable") });
    });
    try {
      const failed = page.waitForResponse(response => new URL(response.url()).pathname.endsWith("/fixed-term"));
      await page.goto(`/people/${id(4000)}?act=CONTRACT_RENEWAL`);
      const sheet = page.getByRole("dialog");
      await expect(sheet).toBeVisible();
      await failed;
      await expect(sheet.getByRole("group", { name: t("lifecycle.renewal.periods"), exact: true })).toBeVisible();
      expect(fixture.unexpected).toEqual([]);
    } finally { held.resolve(); fixture.release(); }
  });

  test(`grade: department names settle before edit controls appear at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const fixture = await mockScreen(page, lifecycleSheetScreens[0], "populated");
    const held = Promise.withResolvers<void>();
    const requested = Promise.withResolvers<void>();
    // Wait for every other card dependency, so absence of edit controls proves the units gate alone.
    const reads = ["employees/" + id(4000), "me/authz", "employment-assignments", "legal-entities",
      "employees/" + id(4000) + "/lifecycle-events", "employees/" + id(4000) + "/contracts",
      "employees/" + id(4000) + "/end-options", "employees/" + id(4000) + "/rrn", "hr/exit-cases"];
    const answered = reads.map(path => page.waitForResponse(response =>
      new URL(response.url()).pathname === `/api/v1/${path}`).then(response => response.finished()));
    await mockRoute(page, "get", "/api/v1/job-titles", { status: 200, json: { items: [{ id: id(4051), kind: "GRADE", label: "G3", grade_rank: 3, active: true }], can_manage: true } });
    await mockRoute(page, "get", "/api/v1/employees/{id}", { status: 200, json: { ...moveDetail, employee: { ...moveDetail.employee, org_unit_id: id(4003) } } });
    await mockRoute(page, "get", "/api/v1/org-units", async () => {
      requested.resolve();
      await held.promise;
      const unit = { status: "ACTIVE" as const, effectiveFrom: "2026-01-01", headcount: 1, updatedAt: AT };
      return { status: 200, json: { items: [
        { ...unit, id: id(4002), name: "본사", kind: "SITE" as const, parentId: null },
        { ...unit, id: id(4003), name: "부서 이름 ".repeat(20), kind: "DEPARTMENT" as const, parentId: id(4002) },
      ] } };
    });
    try {
      await page.goto(`/people/${id(4000)}`);
      await requested.promise;
      await Promise.all(answered);
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      // The page's own loading status, named by its text or by its label (the shell's navigation has its own).
      const main = page.getByRole("main");
      await expect(main.getByRole("status").filter({ hasText: t("common.loading") }).or(main.getByRole("status", { name: t("common.loading"), exact: true })))
        .toHaveAttribute("aria-busy", "true");
      await expect(page.getByRole("button", { name: t("uiRecord.markOf", { field: t("empCard.f.grade"), mark: t("uiRecord.edit") }), exact: true })).toHaveCount(0);
      await page.evaluate(clearShifts);
      held.resolve();
      const sheet = await openGradeFix(page, false);
      const action = sheet.getByRole("button", { name: commitLabel({ kind: "PROMOTE", mode: "apply", count: 1 }), exact: true });
      await expect(action).toBeVisible();
      const grade = sheet.getByRole("radio", { name: "G3", exact: true });
      await expect(grade).toBeVisible();
      await page.evaluate(() => document.fonts.ready);
      await expect(sheet).toContainText("부서 이름");
      await expectStable(page, "grade department");
      expect(fixture.unexpected).toEqual([]);
    } finally { held.resolve(); fixture.release(); }
  });
}

test(`nav: a module that turns ready opens in its place, moving no link after it at 1440px`, async ({ page }) => {
  // The phone has no top bar to move.
  await page.setViewportSize({ width: 1440, height: 900 });
  const fixture = await mockScreen(page, screens[2], "populated");
  let ready = false;
  await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: { ...screenAccess("/org"), is_ops: true } });
  await mockRoute(page, "get", "/api/v1/onboarding/modules", () => ({ status: 200, json: moduleFixtures.ready.map(module =>
    module.key === "attendance" && !ready ? { ...module, ready: false, unblock: "register_employee" as const } : module) }));
  // Another session registers the first employee: the live stream re-reads readiness with no input here.
  await page.addInitScript(at => {
    const fetch = window.fetch;
    window.fetch = (input, init) => {
      const request = input instanceof Request ? input : new Request(input, init);
      if (new URL(request.url).pathname !== "/api/v1/events") return fetch(input, init);
      return Promise.resolve(new Response(new ReadableStream({ start(controller) {
        controller.enqueue(new TextEncoder().encode(": connected\n\n"));
        const emit = () => controller.enqueue(new TextEncoder().encode(`event: change\ndata: ${JSON.stringify({ type: "employee", id: "00000000-0000-4000-8000-000000000999", at })}\n\n`));
        window.addEventListener("record-change", emit);
        request.signal.addEventListener("abort", () => { window.removeEventListener("record-change", emit); controller.close(); }, { once: true });
      } }), { headers: { "content-type": "text/event-stream" } }));
    };
  }, AT);
  try {
    await page.goto("/org");
    const rail = page.getByRole("navigation", { name: t("shell.nav"), exact: true });
    const settings = rail.getByRole("link", { name: t("shell.link.settings"), exact: true });
    await expect(settings).toBeVisible();
    await expect(page.getByRole("tree")).toBeVisible();
    await page.evaluate(() => document.fonts.ready);
    const before = await settings.boundingBox();
    ready = true;
    const reread = page.waitForResponse(r => new URL(r.url()).pathname === "/api/v1/onboarding/modules");
    await page.evaluate(() => window.dispatchEvent(new Event("record-change")));
    await reread;
    await rail.getByRole("link", { name: new RegExp(`^${t("shell.link.todo")}`) }).click();
    await expect(page).toHaveURL(/\/$/);
    await expect(rail.getByRole("link", { name: t("shell.link.attendance"), exact: true })).toHaveAttribute("href", "/attendance");
    // A locked entry and the link it opens into differ by a fraction of a pixel, not a move.
    const after = await settings.boundingBox();
    expect(after!.x).toBeCloseTo(before!.x, 0);
    expect(after!.y).toBe(before!.y);
    expect(fixture.unexpected).toEqual([]);
  } finally { fixture.release(); }
});

test(`nav: in setup the bar is drawn once with the setup checklist, so a late checklist read moves no link at 1440px`, async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const fixture = await mockScreen(page, screens[2], "populated");
  const held = Promise.withResolvers<void>();
  const requested = Promise.withResolvers<void>();
  await mockRoute(page, "get", "/api/v1/users/me", { status: 200, json: { ...user, is_tenant_ops: true, tenant: { name: "Synthetic Co.", phase: "SETUP", go_live_at: null } } });
  await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: { ...screenAccess("/org", "SETUP"), is_ops: true } });
  await page.route("**/api/v1/onboarding/checklist", async route => {
    requested.resolve();
    await held.promise;
    await route.fallback();
  });
  try {
    await page.goto("/org");
    await requested.promise;
    await page.evaluate(clearShifts);
    held.resolve();
    const rail = page.getByRole("navigation", { name: t("shell.nav"), exact: true });
    await expect(rail.getByRole("link", { name: t("shell.link.attendance"), exact: true })).toBeVisible();
    await page.evaluate(() => document.fonts.ready);
    await expectStable(page, "setup bar after a late checklist read");
    expect(fixture.unexpected).toEqual([]);
  } finally { held.resolve(); fixture.release(); }
});

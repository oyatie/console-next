// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtMinutes } from "@console/i18n/format";
import { pressOnceDrawn, startHarness } from "../../../lib/browser-test";
import type { PayrollRun } from "../api";
import { sourceHeaders } from "../domain/wage-source-sheet";

const code = `
import { createElement as e } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { app } from '/apps/web/src/routes/app.ts';
import { payrollRoutes } from '/apps/web/src/routes/payroll.ts';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const root = createRootRoute();
app.update({ getParentRoute: () => root, beforeLoad: undefined });
const router = createRouter({ routeTree: root.addChildren([app.addChildren([...payrollRoutes])]),
  history: createMemoryHistory({ initialEntries: [new URLSearchParams(location.search).get('at')] }) });
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
window.readAgain = () => client.invalidateQueries();
createRoot(document.getElementById('root')).render(e(QueryClientProvider, { client }, e(RouterProvider, { router })));
`;

const id = (n: number) => `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;
const [RUN, ENTITY, GROUP, WORKPLACE] = [id(1), id(2), id(3), id(4)] as const;
const at = "2026-12-01T00:00:00Z";

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => { await loadCatalog("ko"); h = await startHarness("run-decision-figures", code); }, 60_000);
afterAll(async () => { await h?.close(); });

const DECISIONS = [
  ["CALCULATED", "payroll.run.requestApproval", "payroll.run.submitSheetTitle"],
  ["SUBMITTED", "payrollRun.cta.decide", "payrollRun.cta.decide"],
  ["APPROVED", "payrollRun.cta.scheduleDisbursement", "payrollRun.cta.scheduleDisbursement"],
  ["DISBURSEMENT_SCHEDULED", "payrollRun.cta.attestDisbursement", "payrollRun.cta.attestDisbursement"],
] as const satisfies readonly (readonly [PayrollRun["status"], string, string])[];

const figures = (people: number, net: number) => ({ calculated_lines: people, blocked_lines: 0,
  total_gross_won: net + 1000, total_deductions_won: 1000, total_net_won: net });
/** The reads a run's page makes; `run` answers the run's own, and a test's later route goes first. */
const serve = (run: (search: URLSearchParams) => object) => h.page.route("**/api/v1/**", route => {
  const { pathname, searchParams } = new URL(route.request().url());
  const json = (body: unknown) => route.fulfill({ json: body });
  if (pathname === "/api/v1/release-toggles") return json({ enabled: ["payroll-register-filters"] });
  if (pathname === "/api/v1/access/me") return json({ is_ops: false, entries: ["view", "edit"].map(level => ({
    grant_id: level, domain: "pay", level, enforcement: "ENFORCED", scope: { kind: "TENANT" } })) });
  if (pathname === "/api/v1/payroll/pay-groups") return json({ legal_entities: [{ id: ENTITY, name: "Entity" }],
    items: [{ id: GROUP, legal_entity_id: ENTITY, name: "Group" }] });
  if (pathname === "/api/v1/org-structure") return json({ entities: [{ id: ENTITY, name: "Entity", kind: "LEGAL_ENTITY",
    headcount: 120, children: [{ id: WORKPLACE, name: "Plant", kind: "WORKPLACE", headcount: 1, children: [] }] }] });
  if (pathname !== "/api/v1/payroll/runs/" + RUN) return route.fulfill({ status: 404, json: { error: { code: "not_found", message: "" } } });
  return json(run(searchParams));
});
const runDetail = (status: PayrollRun["status"], net: number, filtered = false) => ({
  run: { id: RUN, legal_entity_id: ENTITY, pay_group_id: GROUP, kind: "REGULAR", attribution_month: "2026-12", pay_date: "2027-01-10",
    period_start: "2026-12-01", period_end: "2026-12-31", source_label: "Run", status, calculation_enabled: true, created_at: at, updated_at: at },
  decision_version: `run-at-${net}`,
  legal_basis: {}, source_summary: {}, lines_total: filtered ? 1 : 120, lines_limit: 50, lines_offset: 0,
  lines: [{ id: id(9), employee_id: id(10), employee_display_name: filtered ? "Filtered Person" : "Someone", employee_company: "Entity",
    bank_account_registered: true, calculation_status: "READY_FOR_REVIEW", blockers: [], net_won: 7_000 }],
  missing_bank_account_count: 0, exceptions_open: 0, exceptions_total: 0, disbursement: null, payslip_delivery: null,
  calculation: { version: 1, calculated_at: at, payable: true, kernel_rate_table: "table", ...figures(120, net) },
  lines_calculation: filtered ? figures(1, 7_000) : figures(120, net),
});

// The register may be narrowed while someone decides on the run; the server acts on the whole run, so the sheet says so.
test.each(DECISIONS)("the %s run's decision states the whole run while its register is filtered", async (status, action, title) => {
  const { page } = h;
  await serve(search => runDetail(status, 840_000, ["q", "workplace_id", "attention_only"].some(key => search.has(key))));
  for (const workplace of [undefined, WORKPLACE]) {
    await page.goto(h.url + "?at=" + encodeURIComponent(`/payroll/runs/${RUN}${workplace ? `?workplace=${workplace}` : ""}`));
    if (!workplace) await page.getByLabel(t("payroll.run.findPlaceholder")).fill("Filtered");
    await expect(page.getByText("Filtered Person").first()).toBeVisible({ timeout: 15_000 });
    await page.getByRole("button", { name: t(action) }).first().click();
    const facts = page.getByRole("dialog", { name: t(title) }).locator("dl").first();
    await expect(facts).toContainText(t("payroll.run.personCount", { count: 120 }), { timeout: 15_000 });
    await expect(facts).toContainText(t("payroll.employee.won", { amount: "840,000" }));
    await expect(facts).not.toContainText("7,000");
  }
}, 60_000);

// The approver sees everyone whose confirmed overtime the run pays nothing for, not only those on the page.
test("the approver reads whose confirmed overtime gets nothing, and nothing where every hour is paid", async () => {
  const { page } = h;
  let overtime: object | null = { people: 61, minutes: 15_000 };
  await serve(() => ({ ...runDetail("SUBMITTED", 840_000), overtime_without_pay: overtime }));
  await page.goto(h.url + "?at=" + encodeURIComponent(`/payroll/runs/${RUN}`));
  await page.getByRole("button", { name: t("payrollRun.cta.decide") }).first().click({ timeout: 15_000 });
  const line = page.getByRole("dialog", { name: t("payrollRun.cta.decide") }).getByText(t("approvals.payrollFact.overtime_without_pay"));
  await expect(line.locator("xpath=following-sibling::dd[1]"))
    .toHaveText(t("payrollRun.overtime.summary", { count: 61, hours: fmtMinutes(15_000) }));
  overtime = null;
  await page.evaluate("readAgain()");
  await expect(line).toHaveCount(0);
}, 60_000);

// A pay that names no overtime is not one that names 0 won, and an older server says nothing of it.
test("a question about hours says what the pay has for them", async () => {
  const { page } = h;
  const amounts = { Named: 60_000, Zero: 0, None: null, Older: undefined };
  await serve(() => ({ ...runDetail("CALCULATED", 840_000), exceptions_open: 4, exceptions_total: 4 }));
  await page.route("**/api/v1/payroll/runs/*/exceptions?*", route => route.fulfill({ json: { decision_version: "v", total: 4, open: 4, limit: 50, offset: 0,
    items: Object.entries(amounts).map(([name, won], n) => ({ id: id(20 + n), run_id: RUN, line_id: id(30 + n), employee_id: id(40 + n), employee_display_name: name,
      kind: "OVERTIME_ALLOWANCE", severity: "warn", amount_delta_won: null, overtime_pay_won: won, summary_ko: "", linked_refs: [], detail: { overtime_hours: 4 },
      status: "OPEN", resolved_by: null, resolved_at: null, resolved_reason: null, carried_from_run_id: null, created_at: at })) } }));
  await page.goto(h.url + "?at=" + encodeURIComponent(`/payroll/runs/${RUN}`));
  await page.getByRole("button", { name: t("payrollRun.tool.exceptions") }).first().click({ timeout: 15_000 });
  const asked = t("payrollRun.exceptions.overtimeSummary", { summary: t("payrollRun.exceptions.kind.OVERTIME_ALLOWANCE"), hours: 4 });
  const inPay = (won: string) => t("payrollRun.exceptions.overtimeInPay", { amount: t("payroll.employee.won", { amount: won }) });
  for (const text of [`${asked} · ${inPay("60,000")}`, `${asked} · ${inPay("0")}`, `${asked} · ${t("payrollRun.exceptions.overtimeNotInPay")}`, asked]) {
    await expect(page.getByText(text, { exact: true })).toBeVisible();
  }
}, 60_000);

// Somebody else rejects, recalculates and submits the run again while this sheet is open.
test("an approval of figures that changed under the open sheet is refused, and only a later press decides the ones on screen", async () => {
  const { page } = h;
  let net = 840_000;
  const sent: string[] = [];
  await serve(() => runDetail("SUBMITTED", net));
  await page.route("**/api/v1/payroll/runs/*/decision", route => {
    const version = route.request().postDataJSON().expected_version;
    sent.push(version);
    // The first press is refused for a reason that says nothing about the figures.
    const refusal = sent.length === 1 ? "sod_violation" : version === `run-at-${net}` ? undefined : "stale_version";
    return refusal ? route.fulfill({ status: 409, json: { error: { code: refusal, message: "" } } }) : route.fulfill({ json: runDetail("APPROVED", net) });
  });
  await page.goto(h.url + "?at=" + encodeURIComponent(`/payroll/runs/${RUN}`));
  await page.getByRole("button", { name: t("payrollRun.cta.decide") }).first().click({ timeout: 15_000 });
  const sheet = page.getByRole("dialog", { name: t("payrollRun.cta.decide") });
  await expect(sheet).toContainText("840,000");
  net = 900_000;
  await page.evaluate("readAgain()");
  await expect(sheet).toContainText("900,000");
  const commit = sheet.locator('button[type="submit"]');
  await commit.click();
  await expect(sheet.getByRole("alert")).toContainText(t("payrollRun.error.sod_violation"));
  await expect(commit).toBeEnabled();
  const second = pressOnceDrawn(commit, t("payrollRun.error.stale_version"));
  await commit.click();
  await second;
  await expect(commit).toBeEnabled();
  expect(sent).toEqual(["run-at-840000", "run-at-840000"]);
  await commit.click();
  await expect(sheet).toBeHidden();
  expect(sent).toEqual(["run-at-840000", "run-at-840000", "run-at-900000"]);
}, 60_000);

test("the refusal of a wage file goes away once a corrected one is read", async () => {
  const { page } = h;
  await serve(() => runDetail("ATTENDANCE_CLOSED", 0));
  await page.route("**/api/v1/payroll/runs/*/wage-sources", route => route.fulfill({ status: 409, json: { error: { code: "payroll_source_outdated", message: "" } } }));
  await page.goto(h.url + "?at=" + encodeURIComponent(`/payroll/runs/${RUN}`));
  await page.getByRole("button", { name: t("payrollRun.cta.calculate") }).first().click({ timeout: 15_000 });
  const sheet = page.getByRole("dialog", { name: t("payrollRun.cta.calculate") });
  const choose = (expected_revision: string) => {
    const row: Record<string, string> = { employee_id: id(10), expected_revision, source_ref: "Reviewed", monthly_gross_pay_won: "3000000",
      table_version: "fixture", monthly_income_tax_won: "0", local_income_tax_won: "0" };
    return sheet.locator('input[type="file"]').setInputFiles({ name: "wages.csv", mimeType: "text/csv",
      buffer: Buffer.from([sourceHeaders, sourceHeaders.map(key => row[key] ?? "")].join("\n")) });
  };
  await choose("0");
  await sheet.locator('button[type="submit"]').click();
  await expect(sheet.getByRole("alert")).toContainText(t("payrollRun.error.payroll_source_outdated"));
  await choose("1");
  await expect(sheet.getByRole("alert")).toHaveCount(0);
}, 60_000);

const question = (value: number, status: string) => ({ id: id(20), run_id: RUN, line_id: id(9), employee_id: id(10), employee_display_name: "Someone",
  kind: "OVERTIME_ALLOWANCE", severity: "warn", amount_delta_won: null, summary_ko: "", linked_refs: [], detail: { overtime_hours: value },
  status, resolved_by: null, resolved_at: null, resolved_reason: null, carried_from_run_id: null, created_at: at });

test("a refusal about the pay source goes away once the run is calculated from another one", async () => {
  const { page } = h;
  let version = "v1";
  await serve(() => ({ ...runDetail("CALCULATED", 840_000), exceptions_open: 1, exceptions_total: 1 }));
  await page.route("**/api/v1/payroll/runs/*/exceptions?*", route => route.fulfill({ json: { decision_version: version, total: 1, open: 1, limit: 50, offset: 0, items: [question(4, "OPEN")] } }));
  await page.route("**/api/v1/payroll/runs/*/exceptions/*/resolve", route => route.fulfill({ status: 422, json: { error: { code: "payroll_held_overtime_unverified", message: "" } } }));
  await page.goto(h.url + "?at=" + encodeURIComponent(`/payroll/runs/${RUN}`));
  await page.getByRole("button", { name: t("payrollRun.tool.exceptions") }).first().click({ timeout: 15_000 });
  await page.getByRole("button", { name: t("payrollRun.exceptions.confirm"), exact: true }).click();
  const refusal = page.getByRole("alert").filter({ hasText: t("payrollRun.error.payroll_held_overtime_unverified") });
  await expect(refusal).toBeVisible();
  version = "v2";
  await page.evaluate("readAgain()");
  await expect(refusal).toHaveCount(0);
}, 60_000);

// Somebody else records the bank submission while this sheet, opened for that step, is still on screen.
test("a payment sheet sends the step it was opened for, and offers the one possible now once that was refused", async () => {
  const { page } = h;
  let status = "SCHEDULED";
  const sent: unknown[] = [];
  await serve(() => ({ ...runDetail("DISBURSEMENT_SCHEDULED", 840_000), disbursement: { id: id(30), run_id: RUN, status, scheduled_at: at,
    attested_by: null, attested_at: null, reason: null, created_at: at, updated_at: at } }));
  await page.route("**/api/v1/payroll/runs/*/disbursement/attest", route => {
    sent.push(route.request().postDataJSON().status);
    if (sent.length === 2) status = "PAID";
    return route.fulfill({ status: 409, json: { error: { code: "invalid_transition", message: "" } } });
  });
  await page.goto(h.url + "?at=" + encodeURIComponent(`/payroll/runs/${RUN}`));
  const open = page.getByRole("button", { name: t("payrollRun.cta.attestDisbursement") }).first();
  await open.click({ timeout: 15_000 });
  const sheet = page.getByRole("dialog", { name: t("payrollRun.cta.attestDisbursement") });
  const steps = sheet.getByRole("radio");
  await expect(steps).toHaveCount(1);
  status = "SUBMITTED_TO_BANK";
  const read = page.waitForResponse(`**/api/v1/payroll/runs/${RUN}*`);
  await page.evaluate("readAgain()");
  await read;
  const commit = sheet.locator('button[type="submit"]');
  await expect(steps).toHaveCount(1);
  // The second press of a double click lands as the refusal shows the next step: that step is not taken unseen.
  const second = pressOnceDrawn(commit, t("crud.refused.stale_revision"));
  await commit.click();
  await second;
  await expect(sheet.getByRole("alert")).toContainText(t("crud.refused.stale_revision"));
  await expect(steps).toHaveCount(2);
  await expect(sheet.getByRole("radio", { name: t("payrollRun.disbursement.status.PAID") })).toBeChecked();
  await expect(commit).toBeEnabled();
  expect(sent).toEqual(["SUBMITTED_TO_BANK"]);
  // Somebody else is first once more, and the run is paid: nothing is left to record.
  await commit.click();
  await expect(steps).toHaveCount(0);
  await expect(commit).toHaveCount(0);
  expect(sent).toEqual(["SUBMITTED_TO_BANK", "PAID"]);
}, 60_000);

// Somebody else calculates the run again while its open question is on screen: four hours have become forty.
test.each(["CONFIRM", "HOLD"] as const)("%s of hours that a recalculation changed is refused, and only a later press answers the ones on screen", async action => {
  const { page } = h;
  let hours = 4;
  const sent: string[] = [];
  await serve(() => ({ ...runDetail("CALCULATED", 840_000), exceptions_open: 1, exceptions_total: 1 }));
  await page.route("**/api/v1/payroll/runs/*/exceptions?*", route => route.fulfill({ json: { decision_version: `hours-${hours}`,
    total: 1, open: 1, limit: 50, offset: 0, items: [question(hours, "OPEN")] } }));
  await page.route("**/api/v1/payroll/runs/*/exceptions/*/resolve", route => {
    const answer = route.request().postDataJSON();
    expect(answer.action).toBe(action);
    sent.push(answer.expected_version);
    return answer.expected_version === `hours-${hours}` ? route.fulfill({ json: {} })
      : route.fulfill({ status: 409, json: { error: { code: "stale_version", message: "" } } });
  });
  const summary = (value: number) => t("payrollRun.exceptions.overtimeSummary", { summary: t("payrollRun.exceptions.kind.OVERTIME_ALLOWANCE"), hours: value });
  await page.goto(h.url + "?at=" + encodeURIComponent(`/payroll/runs/${RUN}`));
  await page.getByRole("button", { name: t("payrollRun.tool.exceptions") }).first().click({ timeout: 15_000 });
  await expect(page.getByText(summary(4), { exact: true })).toBeVisible();
  let button = page.getByRole("button", { name: t("payrollRun.exceptions.confirm"), exact: true });
  if (action === "HOLD") {
    await page.getByRole("button", { name: t("payrollRun.exceptions.hold"), exact: true }).click();
    const form = page.getByRole("dialog", { name: t("payrollRun.exceptions.hold") });
    await expect(form).toContainText(summary(4));
    await form.getByRole("textbox").fill("Next month");
    button = form.locator('button[type="submit"]');
  }
  await expect(button).toBeEnabled();
  hours = 40;
  if (action === "HOLD") {
    // Read again behind the form: its answer is still about the hours it opened over.
    await page.evaluate("readAgain()");
    await expect(page.getByRole("dialog")).toContainText(summary(40));
  }
  const second = pressOnceDrawn(button, t("payrollRun.error.stale_version"), summary(40));
  await button.click();
  await second;
  await expect(button).toBeEnabled();
  expect(sent).toEqual(["hours-4"]);
  await button.click();
  await expect.poll(() => sent).toEqual(["hours-4", "hours-40"]);
}, 60_000);

// Somebody else calculates the run again while an answer is on its way: the question it answered is open again.
test("an answer that arrives after a recalculation does not show the question as answered", async () => {
  const { page } = h;
  let hours = 4;
  await serve(() => ({ ...runDetail("CALCULATED", 840_000), exceptions_open: 1, exceptions_total: 1 }));
  await page.route("**/api/v1/payroll/runs/*/exceptions?*", route => route.fulfill({ json: { decision_version: `hours-${hours}`,
    total: 1, open: 1, limit: 50, offset: 0, items: [question(hours, "OPEN")] } }));
  let arrive = () => {};
  const arrived = new Promise<void>(done => { arrive = done; });
  await page.route("**/api/v1/payroll/runs/*/exceptions/*/resolve", async route => {
    await arrived;
    await route.fulfill({ json: question(4, "CONFIRMED") });
  });
  const summary = (value: number) => page.getByText(t("payrollRun.exceptions.overtimeSummary",
    { summary: t("payrollRun.exceptions.kind.OVERTIME_ALLOWANCE"), hours: value }), { exact: true });
  await page.goto(h.url + "?at=" + encodeURIComponent(`/payroll/runs/${RUN}`));
  await page.getByRole("button", { name: t("payrollRun.tool.exceptions") }).first().click({ timeout: 15_000 });
  const confirm = page.getByRole("button", { name: t("payrollRun.exceptions.confirm"), exact: true });
  await confirm.click();
  hours = 40;
  await page.evaluate("readAgain()");
  await expect(summary(40)).toBeVisible();
  const answer = page.waitForResponse("**/resolve");
  arrive();
  await answer;
  await expect(confirm).toBeEnabled();
  await expect(summary(40)).toBeVisible();
}, 60_000);

// An answered question goes to the end of the list the server reads, so the next person's came up under the pointer.
test("a second click at the same spot answers nobody else's question, and the answered one stays where it was", async () => {
  const { page } = h;
  const open = { run_id: RUN, line_id: id(9), kind: "OVERTIME_ALLOWANCE", severity: "warn", amount_delta_won: null, summary_ko: "", linked_refs: [],
    detail: { overtime_hours: 4 }, status: "OPEN", resolved_by: null, resolved_at: null, resolved_reason: null, carried_from_run_id: null, created_at: at };
  const rows = ["First", "Second", "Third", "Fourth"].map((name, n) => ({ ...open, id: id(20 + n), employee_id: id(30 + n), employee_display_name: name }));
  const answered: string[] = [];
  await serve(() => ({ ...runDetail("CALCULATED", 840_000), exceptions_open: 4 - answered.length, exceptions_total: 4 }));
  // A page of three: the answered question also leaves the page it was on.
  await page.route("**/api/v1/payroll/runs/*/exceptions?*", route => route.fulfill({ json: { decision_version: "v", total: 4, open: 4 - answered.length,
    limit: 3, offset: 0, items: rows.toSorted((a, b) => Number(a.status !== "OPEN") - Number(b.status !== "OPEN")).slice(0, 3) } }));
  await page.route("**/api/v1/payroll/runs/*/exceptions/*/resolve", route => {
    const n = rows.findIndex(row => route.request().url().includes(row.id));
    answered.push(rows[n]!.employee_display_name);
    rows[n] = { ...rows[n]!, status: "CONFIRMED" };
    return route.fulfill({ json: rows[n] });
  });
  const names = () => page.getByRole("heading", { name: /^(First|Second|Third|Fourth)$/ }).allTextContents();
  await page.goto(h.url + "?at=" + encodeURIComponent(`/payroll/runs/${RUN}`));
  const tab = page.getByRole("button", { name: t("payrollRun.tool.exceptions") }).first();
  await tab.click({ timeout: 15_000 });
  const confirm = page.getByRole("button", { name: t("payrollRun.exceptions.confirm"), exact: true });
  await expect(confirm).toHaveCount(3);
  const spot = (await confirm.first().boundingBox())!;
  const click = () => page.mouse.click(spot.x + spot.width / 2, spot.y + spot.height / 2);
  await click();
  await page.waitForTimeout(400);
  await click();
  await expect(page.getByText(t("payrollRun.exceptions.status.CONFIRMED"), { exact: true })).toBeVisible();
  await expect(confirm.first()).toBeEnabled();
  expect(answered).toEqual(["First"]);
  expect(await names()).toEqual(["First", "Second", "Third", "Fourth"]);
  // Somebody else answers the second and it leaves the page: a press in the frame that moves the third up decides nothing.
  rows[1] = { ...rows[1]!, status: "CONFIRMED" };
  const pressed = page.evaluate(label => new Promise<void>(done => {
    const observer = new MutationObserver(() => {
      if (document.body.textContent.includes("Second")) return;
      observer.disconnect();
      for (const button of document.querySelectorAll("button")) if (button.textContent === label) button.click();
      done();
    });
    observer.observe(document.body, { childList: true, subtree: true, characterData: true });
  }), t("payrollRun.exceptions.confirm"));
  await page.evaluate("readAgain()");
  await pressed;
  expect(await names()).toEqual(["First", "Third", "Fourth"]);
  await expect(confirm.first()).toBeEnabled();
  expect(answered).toEqual(["First"]);
}, 60_000);

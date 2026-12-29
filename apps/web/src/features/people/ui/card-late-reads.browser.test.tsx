// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, afterEach, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { t } from "@console/i18n";
import { openBrowserTestPage, type Page } from "../../../lib/browser-test";
import { authz, id } from "../../../../../../e2e/mock/fixtures";
import { moveDetail, unplacedTarget } from "../../../../../../e2e/mock/lifecycle-sheets";
import { mockRoute } from "../../../../../../e2e/mock/route";
import type { LifecycleEvent } from "../api";
import { openCardHarness } from "./card-page.browser-harness";

const company = unplacedTarget.structure.entities[0]!, workplace = company.children[0]!;
const COMPANY = company.name, WORKPLACE = workplace.name, UNIT = workplace.children[0]!.name, GRADE = "Grade seven", BEFORE = "Grade six";
const person = { ...moveDetail, employee: { ...moveDetail.employee, employee_number: "E-4000", org_unit_id: id(4003), org_unit: UNIT, grade_label: GRADE }, classification: { ...moveDetail.classification, grade_id: id(4100) } };
const named = { ...person, org_unit_path: [UNIT] };
const placement = { id: id(4200), employee_id: id(4000), legal_entity_id: id(4001), workplace_id: id(4012), valid_from: "2024-03-02", valid_to: null, cause: "HIRE" as const };
const placed = { ...placement, legal_entity_names: { name: COMPANY }, workplace_name: WORKPLACE };
// The four reads the page no longer waits for, each with the last thing it brings.
const LATE = {
  "legal-entities": /\/api\/v1\/legal-entities(\?|$)/,
  "org-units": /\/api\/v1\/org-units(\?|$)/,
  "lifecycle-cases": /\/api\/v1\/employees\/[^/]+\/lifecycle-cases/,
  "directory/people": /\/api\/v1\/directory\/people/,
} as const;
const RECORDS = /\/api\/v1\/employees\/[^/]+\/records/;
const TITLES = /\/api\/v1\/job-titles/;

let card: Awaited<ReturnType<typeof openCardHarness>>;
let page: Page;
beforeAll(async () => {
  card = await openCardHarness("card-late-reads");
  page = card.page;
  await mockRoute(page, "get", "/api/v1/employees/{id}", { status: 200, json: named });
  await mockRoute(page, "get", "/api/v1/employment-assignments", { status: 200, json: { items: [placed] } });
  await mockRoute(page, "get", "/api/v1/employees/{id}/end-options", { status: 200, json: {
    employee_id: id(4000), phase: "OPERATING", exit: { allowed: false, refusal: "exit_case_open" }, open_exit_case_id: id(4300), cancel: { allowed: false, refusal: "employee_void_has_work_records" }, cancel_route: "VOID",
    attestation_required: false, register_confirmation_required: false, updated_at: person.employee.updated_at, can_report_exit: true, can_cancel: true,
  } });
  const grant = { feature: "user_manage", permission: "allow" as const, branch_scope: { kind: "all" as const }, org_wide: true, scoped: false };
  await mockRoute(page, "get", "/api/v1/me/authz", { status: 200, json: { ...authz, capabilities: [...authz.capabilities, grant, { ...grant, feature: "employee_directory_manage" }] } });
  // No account yet: the invite button is what this read adds.
  await mockRoute(page, "get", "/api/v1/directory/people", { status: 200, json: { items: [], total: 0, offset: 0, limit: 20 } });
  await mockRoute(page, "get", "/api/v1/job-titles", { status: 200, json: { items: [[4100, GRADE], [4101, BEFORE]].map(([n, label]) => ({ id: id(Number(n)), kind: "GRADE" as const, label: String(label), grade_rank: 1, active: true })), can_manage: false } });
}, 120_000);
let release = () => {};
// A read a failed test left waiting would hold the next one's.
afterEach(async () => { release(); for (const read of [...Object.values(LATE), RECORDS, TITLES]) await page.unroute(read); });
afterAll(() => card?.close());

/** Opens the record with `read` held; the returned function lets it answer and waits until the page has drawn it. */
async function openWithout(read: RegExp) {
  const held = Promise.withResolvers<void>();
  release = held.resolve;
  await page.route(read, async route => { await held.promise; await route.fallback(); });
  const asked = page.waitForRequest(read);
  await openBrowserTestPage(page, card.url("console"), page.getByRole("heading", { level: 1, name: person.employee.name }));
  await element(page.locator("#s2")).toBeVisible();
  expect((await asked).failure(), "the read is still out: the record did not wait for its time limit").toBeNull();
  return async () => {
    const answered = page.waitForResponse(response => read.test(response.url()));
    held.resolve();
    await (await answered).finished();
    await page.evaluate(() => new Promise<void>(done => { let n = 6; const tick = () => (--n ? requestAnimationFrame(tick) : done()); tick(); }));
  };
}
const elements = () => page.evaluate(() => {
  const drawn = [...document.querySelectorAll<HTMLElement>("main, main *")].filter(el => el.checkVisibility({ visibilityProperty: true }));
  (window as unknown as { drawn: unknown }).drawn = drawn.map(el => [el, el.getBoundingClientRect().toJSON() as DOMRect]);
  return drawn.length;
});
/** What moved of the elements still on the page. A line may grow at its end; its start and its height may not change. */
const moved = () => page.evaluate(() => (window as unknown as { drawn: [HTMLElement, DOMRect][] }).drawn.flatMap(([el, was]) => {
  const now = el.getBoundingClientRect();
  return el.isConnected && el.checkVisibility() && (Math.abs(now.left - was.left) > 0.5 || Math.abs(now.top - was.top) > 0.5 || (el.matches("section, header, nav, dl") && Math.abs(now.height - was.height) > 0.5)) ? [`${el.tagName.toLowerCase()} "${(el.textContent ?? "").slice(0, 40)}" ${was.left},${was.top},${was.height} > ${now.left},${now.top},${now.height}`] : [];
}));

// At 1100 px the invite button needs a line of its own beside the reason a registration cannot be cancelled.
for (const width of [1440, 1280, 1100]) test.each(Object.keys(LATE) as (keyof typeof LATE)[])(`at ${width} px the record is read with its place named before %s answers, and nothing moves when it does`, async read => {
  await page.setViewportSize({ width, height: 900 });
  const answer = await openWithout(LATE[read]);
  const place = page.getByRole("group", { name: t("empCard.place"), exact: true });
  await element(place).toContainText(COMPANY);
  await element(place).toContainText(WORKPLACE);
  await element(place).toContainText(UNIT);
  await element(place).toContainText(GRADE);
  await element(page.locator("#s2").getByRole("link", { name: COMPANY })).toBeVisible();
  const invite = page.getByRole("button", { name: t("people.account.invite"), exact: true });
  await element(invite).toHaveCount(read === "directory/people" ? 0 : 1);
  expect(await elements()).toBeGreaterThan(100);
  await answer();
  expect(await moved()).toEqual([]);
}, 60_000);

test("before the records answer no count is shown and nothing is called empty; the answer then says it without moving a line", async () => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const answer = await openWithout(RECORDS);
  const none = [t("empRec.misc.none"), t("empCard.none")];
  const lists = page.locator("#s5, #s6");
  for (const text of none) await element(lists.getByText(text, { exact: true }).filter({ visible: true })).toHaveCount(0);
  await element(lists.getByText(t("empRec.education.head", { count: 0 }), { exact: true })).toHaveCount(0);
  await element(lists.getByText(t("empCard.family.family", { count: 0 }), { exact: true })).toHaveCount(0);
  await elements();
  await answer();
  for (const text of none) await element(lists.getByText(text, { exact: true }).first()).toBeVisible();
  await element(lists.getByText(t("empRec.education.head", { count: 0 }), { exact: true })).toBeVisible();
  expect(await moved()).toEqual([]);
}, 60_000);

test("before the job titles answer the grade is the one the person's own answer names, never none, and a promotion names neither end", async () => {
  const promoted: LifecycleEvent = {
    id: id(4400), employee_id: id(4000), event_type: "PROMOTE", state: "APPLIED", to_status: "ACTIVE", effective_date: "2026-03-02", comment: "",
    from_grade_id: id(4101), to_grade_id: id(4100), created_by: id(1), created_by_name: "Recorder", created_at: "2026-03-02T00:00:00Z",
    signoffs: { privacy_notice_ack: false, korean_labor_law_ack: false, payroll_cutoff_ack: false, retirement_settlement_ack: false },
  };
  await mockRoute(page, "get", "/api/v1/employees/{id}/lifecycle-events", { status: 200, json: { items: [promoted], head_version: 1, next_cursor: null } });
  const history = page.getByRole("complementary", { name: t("empCard.spine.title"), exact: true });
  const answer = await openWithout(TITLES);
  await element(history).toBeVisible();
  await element(history).not.toContainText("→");
  await element(page.locator("#f-grade")).toContainText(GRADE);
  await element(page.locator("#f-grade")).not.toContainText(t("empCard.none"));
  await answer();
  await element(page.locator("#f-grade")).toContainText(GRADE);
  await element(history).toContainText(t("empCard.spine.arrow", { from: BEFORE, to: GRADE }));
}, 60_000);

test("a server that does not send the names yet leaves the record waiting for the lists, as before", async () => {
  await mockRoute(page, "get", "/api/v1/employees/{id}", { status: 200, json: person });
  await mockRoute(page, "get", "/api/v1/employment-assignments", { status: 200, json: { items: [placement] } });
  const held = Promise.withResolvers<void>();
  release = held.resolve;
  await page.route(LATE["org-units"], async route => { await held.promise; await route.fallback(); });
  await openBrowserTestPage(page, card.url("console"), page.getByRole("heading", { level: 1, name: t("empCard.denied.crumb") }));
  held.resolve();
  const place = page.getByRole("group", { name: t("empCard.place"), exact: true });
  await element(place).toContainText(UNIT);
  await element(place).toContainText(WORKPLACE);
  await element(page.locator("#s2").getByRole("link", { name: COMPANY })).toBeVisible();
}, 60_000);

test("the lists that only fill held places are asked for once the record is drawn, not beside the reads it waits for", async () => {
  await mockRoute(page, "get", "/api/v1/employees/{id}", { status: 200, json: named });
  await mockRoute(page, "get", "/api/v1/employment-assignments", { status: 200, json: { items: [placed] } });
  const held = Promise.withResolvers<void>();
  release = held.resolve;
  const waited = /\/api\/v1\/employees\/[^/]+\/contracts/;
  const later = [LATE["legal-entities"], LATE["org-units"], LATE["lifecycle-cases"]];
  const asked: string[] = [];
  const note = (request: { url(): string }) => { asked.push(new URL(request.url()).pathname); };
  await page.route(waited, async route => { await held.promise; await route.fallback(); });
  page.on("request", note);
  try {
    const reached = page.waitForRequest(waited);
    await openBrowserTestPage(page, card.url("console"), page.getByRole("heading", { level: 1, name: t("empCard.denied.crumb") }).or(page.locator("main")).first());
    await reached;
    await page.evaluate(() => new Promise<void>(done => { let n = 6; const tick = () => (--n ? requestAnimationFrame(tick) : done()); tick(); }));
    expect(asked.filter(path => later.some(read => read.test(path)))).toEqual([]);
    // The history beside the record counts and names its entries from these two: they stay with the first reads.
    expect([RECORDS, TITLES].map(read => asked.some(path => read.test(path)))).toEqual([true, true]);
    held.resolve();
    await element(page.getByRole("heading", { level: 1, name: person.employee.name })).toBeVisible();
    await element.poll(() => later.map(read => asked.some(path => read.test(path)))).toEqual(later.map(() => true));
  } finally {
    page.off("request", note);
    held.resolve();
    await page.unroute(waited);
  }
}, 60_000);

// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type Page } from "@playwright/test";
import type { components } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { EXPERIENCE_KEY } from "../../apps/web/src/lib/prefs";
import { expectAxe, fits } from "../a11y";
import { test } from "../locale-fixture";
import { shot } from "../shots";
import { screens } from "../states/registry";
import { failure, screenAccess } from "./fixtures";
import { mockRoute } from "./route";
import {
  generateSaeonRoster, saeonAdminToken, saeonAdminUser, saeonHeroScheduleMonth, saeonHeroToken, saeonHeroUser, saeonLeaveRequestView,
  saeonMyLeaveApprovalPreview, saeonMyLeaveOverview, saeonMyLeaveTeamOverlap, saeonUniverse, saeonWorklistInbox,
} from "./saeon";
import { mockScreen } from "./screen";

type S = components["schemas"];
type Detail = S["ApprovalDocumentDetail"];

test.beforeAll(() => loadCatalog("ko"));

const days = (n: number) => n.toFixed(6);
const iso = (date: string, add: number) => new Date(Date.parse(`${date}T00:00:00Z`) + add * 86_400_000).toISOString().slice(0, 10);
const requestId = (index: number) => `leave:00000000-0000-4000-8a00-${String(index + 1).padStart(12, "0")}`;

// People, workplaces and units of the shared synthetic company.
const roster = generateSaeonRoster();
const person = (index: number) => roster[1_300 + index]!;
const UNIT = saeonUniverse.adminActor.unit;
const WORDS = "Nobody else is on duty that day";
const LONG = { name: "NGUYEN THI PHUONG THAO", workplace: "Synthetic Plant Number Two", unit: "Outbound Logistics Quality Section" };

// First day, last day, balance now, others away, people in the unit; am or pm for a half day.
const REQUESTS: [string, string, number, number, number, ("am" | "pm")?][] = [
  ["2026-12-24", "2026-12-24", 16.5, 5, 33],
  ["2026-12-24", "2026-12-24", 18, 5, 33],
  ["2026-12-24", "2026-12-24", 4, 5, 33],
  ["2026-12-23", "2026-12-24", 14.5, 5, 33],
  ["2026-12-31", "2026-12-31", 7, 0, 33],
  ["2026-12-18", "2026-12-18", 18.5, 0, 33, "pm"],
  ["2026-12-28", "2026-12-31", 13, 1, 31],
  ["2026-12-15", "2026-12-16", 7, 0, 31],
  ["2026-12-17", "2026-12-17", 11.5, 0, 14, "am"],
  ["2026-12-30", "2026-12-31", 9.5, 0, 19],
  ["2026-12-24", "2026-12-24", 11.5, 0, 9],
];

function leaveDocument(index: number, more: Partial<Detail> = {}): Detail {
  const [start_date, end_date, balance, others_away, unit_headcount, half] = REQUESTS[index]!;
  const { name, place: workplace } = person(index);
  const span = (Date.parse(end_date) - Date.parse(start_date)) / 86_400_000 + 1;
  const charge = half ? 0.5 : span;
  return {
    id: requestId(index), box: "pending", title: name, summary: "", document_no: `LV-2026-12-A0${index}B4C`,
    decision_refusal: null, source: { key: "leave", label: t("approvals.source.leave") }, status: { key: "IN_APPROVAL" },
    requester: { id: `00000000-0000-4000-8b00-${String(index + 1).padStart(12, "0")}`, name },
    requested_at: "2026-12-07T08:12:00+09:00", facts: [], revision: 1, step_up_required: false,
    route: [{ id: `00000000-0000-4000-8a00-${String(index + 1).padStart(12, "0")}`, role_key: "leave_approve", step_kind: "APPROVE", assignee: "", state: "current", decision: "PENDING" }],
    viewer: { kind: "employee", id: `00000000-0000-4000-8c00-${String(index + 1).padStart(12, "0")}` },
    leave: {
      leave_type: half ? "half_day" : "annual", partial_day_period: half ?? null, start_date, end_date, workplace, unit: UNIT,
      charge_units: days(charge), remaining_units: days(balance), remaining_after_units: days(balance - charge), unit_headcount, others_away,
      days: Array.from({ length: span }, (_, day) => ({ date: iso(start_date, day), scheduled_minutes: 480, day_off: null, charge_units: days(charge / span), others_away })),
      others: others_away < 5 ? [] : [20, 21, 1, 2, 3, 0].filter(other => other !== index).slice(0, 5).map(other => ({
        name: person(other).name, leave_type: other === 21 ? "half_day" : "annual", partial_day_period: other === 21 ? "pm" : null,
        start_date: other === 3 ? "2026-12-23" : "2026-12-24", end_date: "2026-12-24", status: other >= 20 ? "approved" : "pending",
      })),
    },
    body: [], fingerprint: `leave-${index}-r1`, consequence: "final", opinion_max: 500,
    my_actions: { kind: "approve", step_up_required: false, time_change: { available: false, on_duty: 27 } },
    ...more,
  };
}

/** The day the approver reads the list: two of the requests have begun by then. */
const NOW = new Date("2026-12-18T09:00:00+09:00");

async function setup(page: Page, overrides: Record<number, Partial<Detail>> = {}) {
  await page.clock.setFixedTime(NOW);
  await page.addInitScript(key => localStorage.setItem(key, "console"), EXPERIENCE_KEY);
  const fixture = await mockScreen(page, screens[0], "empty");
  const access = ["/org", "/people", "/attendance", "/settings"].map(path => screenAccess(path));
  await mockRoute(page, "post", "/api/v1/auth/token/refresh", { status: 200, json: saeonAdminToken() });
  await mockRoute(page, "get", "/api/v1/users/me", { status: 200, json: saeonAdminUser() });
  await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: { ...access[0]!, entries: access.flatMap(entry => entry.entries) } });
  await mockRoute(page, "get", "/api/v1/me/action-inbox", { status: 200, json: saeonWorklistInbox() });
  const documents = new Map(REQUESTS.map((_, index) => [requestId(index), leaveDocument(index, overrides[index])]));
  const decisions: S["ApprovalDecisionRequest"][] = [];
  await mockRoute(page, "get", "/api/v1/approvals", request => {
    const box = new URL(request.url()).searchParams.get("box") ?? "pending";
    // As the server lists them: the leave that starts first at the top.
    const waiting = [...documents.values()].filter(document => document.box === "pending")
      .sort((a, b) => a.leave!.start_date.localeCompare(b.leave!.start_date));
    const items = box === "pending" ? waiting : box === "completed" ? [...documents.values()].filter(document => document.box === "completed") : [];
    return { status: 200, json: {
      items, focused: null, counts: { pending: waiting.length, upcoming: 0, requested: 0, reference: 0, completed: documents.size - waiting.length },
      sources: [{ key: "leave", label: t("approvals.source.leave"), count: waiting.length }], next_cursor: null,
    } };
  });
  const decided = (id: string, key: string) => documents.set(id, { ...documents.get(id)!, box: "completed", status: { key }, my_actions: { kind: "none" } });
  await mockRoute(page, "get", "/api/v1/approvals/{id}", request => {
    const document = documents.get(decodeURIComponent(new URL(request.url()).pathname.split("/").pop()!));
    return document ? { status: 200, json: document } : { status: 404, json: failure("not_found") };
  });
  await mockRoute(page, "post", "/api/v1/approvals/{id}/decision", request => {
    const body = request.postDataJSON() as S["ApprovalDecisionRequest"];
    decisions.push(body);
    const status = ({ APPROVE: "APPROVED", REJECT: "REJECTED", RETURN: "RETURNED", TIME_CHANGE: "TIME_CHANGE" } as const)[body.decision];
    decided(decodeURIComponent(new URL(request.url()).pathname.split("/").at(-2)!), status);
    return { status: 200, json: { decision: status, status } };
  });
  return { fixture, documents, decisions, decided };
}

const table = (page: Page) => page.getByRole("grid", { name: t("approvals.list"), exact: true });
/** The decided request's row in the completed box, which says how it ended. */
const completed = async (page: Page, index: number) => {
  await page.goto("/approvals?box=completed");
  return table(page).locator(`tbody tr[data-id="${requestId(index)}"]`);
};

for (const width of [1440, 1280]) {
  test(`waiting leave is approved in bulk, and each one not approved is named with why, at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const { fixture, documents, decided } = await setup(page);
    const changed = requestId(2), short = requestId(7);
    await mockRoute(page, "post", "/api/v1/approvals/bulk-decision", request => {
      const { items } = request.postDataJSON() as S["ApprovalBulkDecisionRequest"];
      // Each is approved at the charge its row showed.
      expect(items.map(({ id, charge_units }) => [id, charge_units])).toEqual(items.map(({ id }) => [id, documents.get(id)!.leave!.charge_units]));
      return { status: 200, json: { results: items.map(({ id }) => {
        if (id === changed) return { id, status: "REFUSED" as const, error_code: "approval_document_changed" };
        if (id === short) return { id, status: "REFUSED" as const, error_code: "leave_balance_insufficient" };
        decided(id, "APPROVED");
        return { id, status: "DECIDED" as const, decision: "APPROVED", document_status: "APPROVED" };
      }) } };
    });
    try {
      await page.goto("/approvals?source=leave");
      const rows = table(page).locator("tbody tr[data-id]");
      await expect(rows).toHaveCount(REQUESTS.length);
      await expect(rows.first()).toContainText(person(7).name);
      await expect(rows.filter({ hasText: t("approvals.leave.begun") })).toHaveCount(2);
      await expect(rows.filter({ hasText: person(0).name })).toContainText(t("approvals.leave.ofPeople", { count: 5, total: 33 }));
      const top = (await rows.first().boundingBox())!.y;
      await page.getByRole("checkbox", { name: t("approvals.select.all"), exact: true }).check();
      await expect(page.getByText(t("approvals.bulk.selected", { count: REQUESTS.length }), { exact: true })).toBeVisible();
      expect((await rows.first().boundingBox())!.y).toBe(top);
      await fits(page, `leave inbox ${width}`);
      await shot(page, `inbox-bulk-${width}`);
      await page.getByRole("button", { name: t("approvals.bulk.approve"), exact: true }).click();
      const result = page.locator("main").getByRole("status").filter({ hasText: t("approvals.bulk.receipt", { decided: REQUESTS.length - 2, refused: 2 }) });
      await expect(result).toContainText(person(2).name);
      await expect(result).toContainText(t("approvals.viewer.changed"));
      await expect(result).toContainText(person(7).name);
      await expect(result).toContainText(t("common.failed.code.leave_balance_insufficient"));
      await expect(rows).toHaveCount(2);
      expect([...documents.values()].filter(document => document.box === "completed")).toHaveLength(REQUESTS.length - 2);
      await expectAxe(page, `leave inbox ${width}`);
      await shot(page, `inbox-result-${width}`);
      expect(fixture.unexpected).toEqual([]);
    } finally { fixture.release(); }
  });

  test(`one request opens, is approved in two clicks, and the next one opens in its place at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const { fixture, decisions } = await setup(page);
    try {
      await page.goto("/approvals");
      const row = table(page).locator(`tbody tr[data-id="${requestId(3)}"]`);
      await row.click();
      const pane = page.locator('aside[data-pane="record"]');
      await expect(pane).toContainText(person(3).name);
      const perDay = pane.getByRole("table", { name: t("approvals.leave.days"), exact: true });
      await expect(perDay.locator("tbody tr")).toHaveCount(2);
      await shot(page, `inbox-open-${width}`);
      await pane.getByRole("button", { name: t("composer.verb.approve"), exact: true }).click();
      await expect(row).toHaveCount(0);
      await expect(pane).toContainText(t("approvals.receipt.approvedFinal"));
      // The row below it: the first of those that start the day after.
      const approve = pane.getByRole("button", { name: t("composer.verb.approve"), exact: true });
      const head = pane.getByRole("article").getByRole("heading");
      await expect(head).toContainText(person(0).name);
      await expect(head).toBeFocused();
      await expect(pane.getByText(t("approvals.leave.done.APPROVED"))).toContainText(person(3).name);
      // The pointer still stands on the button: it waits there, and says so, until the pointer has left.
      await expect(approve).toBeDisabled();
      await expect(pane.getByText(t("uiApprovalCard.underPointer"), { exact: true })).toBeVisible();
      await expectAxe(page, `next leave request ${width}`);
      await shot(page, `inbox-next-waits-${width}`);
      await page.mouse.move(400, 300);
      await expect(approve).toBeEnabled();
      await fits(page, `next leave request ${width}`);
      await shot(page, `inbox-next-${width}`);
      expect(decisions).toEqual([{ decision: "APPROVE", seen_fingerprint: "leave-3-r1", opinion: "" }]);
      await expect((await completed(page, 3)).getByText(t("leave.status.approved"), { exact: true })).toBeVisible();
      expect(fixture.unexpected).toEqual([]);
    } finally { fixture.release(); }
  });

  test(`the request on its own page shows the days, who is away, and sends a time change with its message, at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const { fixture, decisions } = await setup(page, { 0: { my_actions: { kind: "approve", step_up_required: false, time_change: { available: true, on_duty: 0 } } } });
    try {
      await page.goto(`/approvals/${encodeURIComponent(requestId(1))}`);
      const decision = page.locator('[data-pattern="document-decision"]');
      // Somebody would still be at work: the server would refuse another time, so it is not offered.
      await expect(decision.getByRole("button", { name: t("composer.verb.approve"), exact: true })).toBeEnabled();
      await expect(decision.getByRole("button", { name: t("approvals.leave.timeChange"), exact: true })).toHaveCount(0);
      await expect(decision.getByRole("button", { name: t("uiApprovalCard.reject"), exact: true })).toHaveCount(0);
      await shot(page, `viewer-${width}`);

      await page.goto(`/approvals/${encodeURIComponent(requestId(0))}`);
      await expect(decision.getByRole("table", { name: t("approvals.leave.others"), exact: true }).locator("tbody tr")).toHaveCount(5);
      await expect(decision).toContainText(t("approvals.leave.nobodyOnDuty"));
      await fits(page, `leave viewer ${width}`);
      await expectAxe(page, `leave viewer ${width}`);
      await decision.getByRole("button", { name: t("approvals.leave.timeChange"), exact: true }).click();
      const send = decision.getByRole("button", { name: t("approvals.leave.timeChangeSend"), exact: true });
      await expect(send).toBeDisabled();
      await decision.getByRole("textbox", { name: t("approvals.leave.timeChangeMessage") }).fill(WORDS);
      await shot(page, `time-change-${width}`);
      await send.click();
      await expect(decision.getByRole("status")).toHaveText(t("approvals.leave.timeChangeSent"));
      expect(decisions).toEqual([{ decision: "TIME_CHANGE", seen_fingerprint: "leave-0-r1", opinion: WORDS }]);
      await expect(await completed(page, 0)).toContainText(t("leave.status.consult"));
      expect(fixture.unexpected).toEqual([]);
    } finally { fixture.release(); }
  });
}

for (const width of [1440, 1280]) {
  test(`a long name and department leave the dates on one line and every column in view at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const long = leaveDocument(6);
    const { fixture } = await setup(page, { 6: {
      title: LONG.name, requester: { ...long.requester!, name: LONG.name }, leave: { ...long.leave!, workplace: LONG.workplace, unit: LONG.unit },
    } });
    try {
      await page.goto("/approvals?source=leave");
      const row = table(page).locator(`tbody tr[data-id="${requestId(6)}"]`);
      await expect(row).toContainText(LONG.name);
      const other = (await table(page).locator(`tbody tr[data-id="${requestId(0)}"]`).boundingBox())!;
      // A row of the same height as its neighbours holds one line in every cell.
      expect((await row.boundingBox())!.height).toBe(other.height);
      await expect(row.getByTitle(`${LONG.workplace} › ${LONG.unit}`, { exact: true })).toBeVisible();
      await fits(page, `long leave name ${width}`);
      const list = page.locator("main");
      const last = (await row.locator("td").last().boundingBox())!, box = (await list.boundingBox())!;
      expect(last.x + last.width).toBeLessThanOrEqual(box.x + box.width);
      await shot(page, `inbox-long-name-${width}`);
      expect(fixture.unexpected).toEqual([]);
    } finally { fixture.release(); }
  });
}

test("three requests are decided in a row, one press each, and a press repeated in place decides nobody else", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { fixture, decisions } = await setup(page);
  try {
    await page.goto("/approvals");
    const pane = page.locator('aside[data-pane="record"]');
    const approve = pane.getByRole("button", { name: t("composer.verb.approve"), exact: true });
    const head = pane.getByRole("article").getByRole("heading");
    // As the list orders them: the two that have begun, then the half day.
    for (const [index, next] of [[7, 8], [8, 5], [5, 3]] as const) {
      await expect(head).toContainText(person(index).name);
      await expect(approve).toBeEnabled();
      const { x, y, width, height } = (await approve.boundingBox())!;
      const at = [x + width / 2, y + height / 2] as const;
      await page.mouse.click(...at);
      await expect(head).toContainText(person(next).name);
      await page.mouse.click(...at);
      await page.mouse.click(...at);
      await expect(approve).toBeDisabled();
      await shot(page, `three-in-a-row-${index}-1440`);
      await page.mouse.move(at[0], at[1] - 200);
    }
    expect(decisions.map(({ seen_fingerprint }) => seen_fingerprint)).toEqual(["leave-7-r1", "leave-8-r1", "leave-5-r1"]);
    expect(fixture.unexpected).toEqual([]);
  } finally { fixture.release(); }
});

test("on a phone each request is a card, and the next one opens after a decision", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const { fixture } = await setup(page);
  try {
    await page.goto("/approvals?source=leave");
    const card = table(page).locator(`tbody tr[data-id="${requestId(7)}"]`);
    await expect(card).toContainText(t("approvals.leave.begun"));
    await fits(page, "leave cards 390");
    await expectAxe(page, "leave cards 390");
    await shot(page, "inbox-390");
    // With others away the request is taller than the screen: its button is reached by scrolling down.
    await table(page).locator(`tbody tr[data-id="${requestId(3)}"]`).click({ position: { x: 200, y: 60 } });
    const pane = page.locator('aside[data-pane="record"]');
    await expect(pane).toContainText(person(3).name);
    await shot(page, "inbox-open-390");
    const approve = pane.getByRole("button", { name: t("composer.verb.approve"), exact: true });
    const back = pane.getByRole("button", { name: t("common.back"), exact: true });
    await approve.scrollIntoViewIfNeeded();
    await expect(back).not.toBeInViewport();
    await approve.click();
    const head = pane.getByRole("article").getByRole("heading");
    await expect(head).toContainText(person(0).name);
    await expect(back).toBeFocused();
    // Whose request it now is reads on the screen as it opens, and beside the button that decides it.
    await expect(back).toBeInViewport({ ratio: 1 });
    await expect(pane.getByText(person(0).name).first()).toBeInViewport({ ratio: 1 });
    await shot(page, "inbox-next-390");
    await approve.scrollIntoViewIfNeeded();
    await expect(head).toBeInViewport({ ratio: 1 });
    await fits(page, "next leave request 390");
    await expectAxe(page, "next leave request 390");
    await shot(page, "inbox-next-decision-390");
    expect(fixture.unexpected).toEqual([]);
  } finally { fixture.release(); }
});

test("a request that cannot be approved says why beside the button, and Home opens it", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { fixture } = await setup(page, { 4: {
    decision_refusal: "leave_period_closed", my_actions: { kind: "approve", step_up_required: false, time_change: { available: false, on_duty: 27 }, send_back: { reject: false } },
  } });
  const inbox = saeonWorklistInbox();
  const item: S["ActionInboxItem"] = {
    ...inbox.items[0]!, id: requestId(4), kind: "leave_request", ref: "LV-2026-12-A04B4C", title: person(4).name, due: undefined, days_remaining: null, who: undefined, site: undefined, fold_key: undefined,
    context: { leave: { leave_type: "annual", partial_day_period: null, start_date: "2026-12-31", end_date: "2026-12-31" } },
    links: [{ kind: "approval_run", id: requestId(4) }],
  };
  await mockRoute(page, "get", "/api/v1/me/action-inbox", { status: 200, json: { ...inbox, items: [item], total: 1 } });
  try {
    await page.goto("/inbox");
    const task = page.locator(`tbody tr[data-id="${requestId(4)}"]`);
    await expect(task).toContainText(t("home.part.leave"));
    await expect(task).toContainText(person(4).name);
    await shot(page, "home-1440");
    await task.getByRole("link", { name: t("home.inbox.open"), exact: true }).click();
    const decision = page.locator('[data-pattern="document-decision"]');
    await expect(decision.getByRole("button", { name: t("composer.verb.approve"), exact: true })).toBeDisabled();
    await expect(decision.getByText(t("approvals.leave.periodClosed"), { exact: true })).toHaveCount(1);
    await expect(decision.getByRole("button", { name: t("uiApprovalCard.return"), exact: true })).toBeEnabled();
    await expect(decision.getByRole("button", { name: t("uiApprovalCard.reject"), exact: true })).toHaveCount(0);
    expect(fixture.unexpected).toEqual([]);
  } finally { fixture.release(); }
});

test("leave for more days than are left is rejected or returned, and only approval is closed", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const over = (index: number): Partial<Detail> => ({
    leave: { ...leaveDocument(index).leave!, remaining_units: days(0.5), remaining_after_units: days(0.5 - Number(leaveDocument(index).leave!.charge_units)) },
    decision_refusal: "leave_balance_insufficient",
    my_actions: { kind: "approve", step_up_required: false, time_change: { available: false, on_duty: 27 }, send_back: { reject: true } },
  });
  const { fixture, decisions } = await setup(page, { 3: over(3), 4: over(4) });
  try {
    await page.goto(`/approvals/${encodeURIComponent(requestId(3))}`);
    const decision = page.locator('[data-pattern="document-decision"]');
    await expect(decision).toContainText(t("common.failed.code.leave_balance_insufficient"));
    await expect(decision.getByRole("button", { name: t("composer.verb.approve"), exact: true })).toBeDisabled();
    await expect(decision.getByRole("button", { name: t("uiApprovalCard.reject"), exact: true })).toBeEnabled();
    await expectAxe(page, "leave over balance");
    await shot(page, "over-balance-1440");
    await decision.getByRole("button", { name: t("uiApprovalCard.return"), exact: true }).click();
    await decision.getByRole("button", { name: t("uiApprovalCard.return"), exact: true }).click();
    await expect(decision.getByRole("status")).toHaveText(t("approvals.receipt.returned"));

    await page.goto(`/approvals/${encodeURIComponent(requestId(4))}`);
    await decision.getByRole("button", { name: t("uiApprovalCard.reject"), exact: true }).click();
    await decision.getByRole("button", { name: t("uiApprovalCard.reject"), exact: true }).click();
    await expect(decision.getByRole("status")).toHaveText(t("approvals.receipt.rejected"));
    expect(decisions).toEqual([
      { decision: "RETURN", seen_fingerprint: "leave-3-r1", opinion: "" },
      { decision: "REJECT", seen_fingerprint: "leave-4-r1", opinion: "" },
    ]);
    await expect((await completed(page, 3)).getByText(t("approvals.status.returned"), { exact: true })).toBeVisible();
    expect(fixture.unexpected).toEqual([]);
  } finally { fixture.release(); }
});

test("the applicant takes back a request nobody has decided", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.addInitScript(key => localStorage.setItem(key, "console"), EXPERIENCE_KEY);
  const fixture = await mockScreen(page, screens[0], "empty");
  await mockRoute(page, "post", "/api/v1/auth/token/refresh", { status: 200, json: saeonHeroToken() });
  await mockRoute(page, "get", "/api/v1/users/me", { status: 200, json: saeonHeroUser() });
  await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: { ...screenAccess("/account"), is_ops: false, entries: [] } });
  await mockRoute(page, "get", "/api/v1/release-toggles", { status: 200, json: { enabled: ["leave-approval-grants"] } });
  await mockRoute(page, "get", "/api/v1/attendance/me/schedule", request =>
    ({ status: 200, json: saeonHeroScheduleMonth(new URL(request.url()).searchParams.get("month") ?? "2026-11") }));
  await mockRoute(page, "get", "/api/v2/me/leave/team-overlap", { status: 200, json: saeonMyLeaveTeamOverlap() });
  await mockRoute(page, "get", "/api/v2/me/leave/approval-preview", { status: 200, json: saeonMyLeaveApprovalPreview() });
  const overview = saeonMyLeaveOverview();
  const pending = { ...overview.requests.items[0]!, id: "00000000-0000-4000-8a00-000000000098", status: "pending" as const, decision_comment: undefined };
  let items = [pending];
  await mockRoute(page, "get", "/api/v2/me/leave", () => ({ status: 200, json: { ...overview, requests: { ...overview.requests, items } } }));
  const withdrawn: string[] = [];
  await mockRoute(page, "post", "/api/v2/leave/requests/{id}/withdraw", request => {
    withdrawn.push(new URL(request.url()).pathname.split("/").at(-2)!);
    items = [];
    return { status: 204 };
  });
  try {
    await page.goto("/leave");
    const withdraw = page.getByRole("button", { name: new RegExp(`^${t("composer.verb.withdraw")}: `) });
    await withdraw.click();
    const dialog = page.getByRole("dialog", { name: t("leave.withdraw.title") });
    await expectAxe(page, "withdraw leave");
    await shot(page, "employee-withdraw-1440");
    await dialog.getByRole("button", { name: t("composer.verb.withdraw"), exact: true }).click();
    await expect(dialog).toHaveCount(0);
    await expect(withdraw).toHaveCount(0);
    expect(withdrawn).toEqual([pending.id]);
    expect(fixture.unexpected).toEqual([]);
  } finally { fixture.release(); }
});

test("the applicant reads who decides, sends one request once, and reads why another time was asked for", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.clock.install({ time: new Date("2026-11-20T09:00:00+09:00") });
  await page.addInitScript(key => localStorage.setItem(key, "console"), EXPERIENCE_KEY);
  const fixture = await mockScreen(page, screens[0], "empty");
  await mockRoute(page, "post", "/api/v1/auth/token/refresh", { status: 200, json: saeonHeroToken() });
  await mockRoute(page, "get", "/api/v1/users/me", { status: 200, json: saeonHeroUser() });
  await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: { ...screenAccess("/account"), is_ops: false, entries: [] } });
  await mockRoute(page, "get", "/api/v1/attendance/me/schedule", request =>
    ({ status: 200, json: saeonHeroScheduleMonth(new URL(request.url()).searchParams.get("month") ?? "2026-11") }));
  await mockRoute(page, "get", "/api/v2/me/leave/team-overlap", { status: 200, json: saeonMyLeaveTeamOverlap() });
  const step = (approver_name: string | null, step_kind = "approver") => ({ order: 1, step_kind, role_label: "Leave approver", approver_name, approver_position: null });
  let steps = [0, 1, 2].map(index => step(person(index).name));
  await mockRoute(page, "get", "/api/v2/me/leave/approval-preview", () => ({ status: 200, json: saeonMyLeaveApprovalPreview({ steps }) }));
  const overview = saeonMyLeaveOverview();
  const consult = { ...overview.requests.items[0]!, id: "00000000-0000-4000-8a00-000000000099", status: "time_change_consult" as const, decision_comment: WORDS };
  await mockRoute(page, "get", "/api/v2/me/leave", { status: 200, json: { ...overview, requests: { ...overview.requests, items: [consult] } } });
  let sent = 0;
  await mockRoute(page, "post", "/api/v2/leave/requests", request => { sent++; return { status: 201, json: saeonLeaveRequestView(request.postDataJSON() as S["LeaveCreateRequest"]) }; });
  try {
    await page.goto("/leave");
    const form = page.locator('[data-pattern="form"]');
    await expect(form).toContainText(t("leave.teamOverlap.membersAndMore", { names: `${person(0).name}, ${person(1).name}`, count: 1 }));
    await expect(form).toContainText(WORDS);
    const submit = form.getByRole("button", { name: t("leave.submit"), exact: true });
    await submit.click();
    await expect(form).toContainText(t("leave.receipt.title"));
    await expect(submit).toBeDisabled();
    expect(sent).toBe(1);
    await shot(page, "employee-sent-1440");

    steps = [step(null, "branch_hr")];
    await page.reload();
    await expect(form).toContainText(t("leave.approval.branchHr"));
    expect(fixture.unexpected).toEqual([]);
  } finally { fixture.release(); }
});

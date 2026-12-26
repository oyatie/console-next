// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element, type Route } from "@playwright/test";
import { AxeBuilder } from "@axe-core/playwright";
import { loadCatalog, t } from "@console/i18n";
import { fmtDateShortWeekday } from "@console/i18n/format";
import { dropRoutes, startFixtureServer, type Page } from "../../../lib/browser-test";
import { commitLabel } from "../../../ui/composer/actions";

const [fixture] = Object.values(import.meta.glob<string>("./approval-decision.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let harness: Awaited<ReturnType<typeof startFixtureServer>>;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  harness = await startFixtureServer("ask-other-days");
  page = harness.page;
}, 60_000);
afterAll(async () => { await harness?.close(); });

const served = {
  id: "approval-1", box: "pending", title: "Avery One", summary: "", document_no: "LV-2098-12-1", source: { key: "leave" }, status: { key: "IN_APPROVAL" },
  requester: { id: "account-1", name: "Avery One" }, requested_at: "2098-12-01T01:00:00Z", facts: [], body: [], route: [], viewer: null,
  revision: 4, fingerprint: "leave-1-r4", consequence: "final", opinion_max: 998,
  my_actions: { kind: "approve", step_up_required: false, time_change: { available: false, on_duty: 9 }, ask_other_days: true },
  leave: { leave_type: "annual", partial_day_period: null, start_date: "2098-12-22", end_date: "2098-12-23", workplace: "Plant", unit: "Line", charge_units: "2.000000", remaining_units: "9.000000", remaining_after_units: "7.000000", unit_headcount: 10, others_away: 0, days: [], others: [] },
};
const refusal = (route: Route, code: string) => route.fulfill({ status: 409, json: { error: { code, message: code } } });

/** Opens one waiting request; Monday the 29th to Tuesday can be suggested, Wednesday the 24th is taken. */
async function open(more: object = {}) {
  const sent: unknown[] = [];
  let asked: object | undefined;
  await dropRoutes(page);
  await page.route("**/ask-other-days-test*", route => route.fulfill({ contentType: "text/html", body: `<!doctype html><html lang="ko"><title>Leave</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
  await page.route(url => url.pathname === "/api/v1/release-toggles", route => route.fulfill({ json: { enabled: ["approvals", "leave-approval-grants"] } }));
  await page.route(url => url.pathname === "/api/v1/approvals/approval-1", route => {
    const document = { ...served, ...more };
    return route.fulfill({ json: asked ? { ...document, revision: 5, fingerprint: "leave-1-r5", leave: { ...document.leave, other_days: asked }, my_actions: { ...document.my_actions, ask_other_days: false } } : document });
  });
  await page.route(url => url.pathname === "/api/v2/leave/requests/approval-1/other-days", route => {
    const request = route.request();
    if (request.method() === "GET") {
      const start = new URL(request.url()).searchParams.get("start_date");
      return start === "2098-12-29" ? route.fulfill({ json: { end_date: "2098-12-30" } }) : refusal(route, "leave_overlapping_request");
    }
    const body = request.postDataJSON() as Record<string, unknown>;
    sent.push(body);
    asked = { asked_by: "Kim Approver", start_date: body.start_date, end_date: body.end_date, message: body.message, kept: false };
    return route.fulfill({ status: 204 });
  });
  await page.goto(`${harness.url}ask-other-days-test?host=console-page`);
  await button(commitLabel({ kind: "entityRecord", mode: "approve" })).waitFor();
  return sent;
}
const button = (name: string) => page.getByRole("button", { name, exact: true });
const day = () => page.getByRole("textbox", { name: t("approvals.leave.otherDaysDay") });
const typed = async (text: string) => { await day().focus(); await day().fill(text); await day().press("Tab"); };

test("asking for another day by keyboard sends the days the server gave, and leaves the request to be decided", async () => {
  const sent = await open();
  await button(t("approvals.leave.otherDays")).press("Enter");
  await element(page.getByRole("heading", { name: t("approvals.leave.otherDays"), exact: true })).toBeFocused();
  await element(page.getByText(t("approvals.leave.otherDaysThen"))).toBeVisible();
  // A day that could not be filed is said at the field, and is not sent.
  await typed("2098-12-24");
  await element(page.getByText(t("common.failed.code.leave_overlapping_request"))).toBeVisible();
  await element(button(t("approvals.leave.otherDaysSend"))).toBeDisabled();
  // Longer leave says where it would end.
  await typed("2098-12-29");
  await element(page.getByText(t("leave.history.period", { start: fmtDateShortWeekday("2098-12-29"), end: fmtDateShortWeekday("2098-12-30") }))).toBeVisible();
  await page.getByRole("textbox", { name: t("approvals.leave.timeChangeMessage") }).fill("The line is short");
  // Whatever the decision says while it waits, kept as it is drawn: it is gone again within a second.
  await page.evaluate(() => {
    const said = ((window as { said?: Set<string> }).said = new Set());
    new MutationObserver(() => document.querySelectorAll("[id$='-blocked']").forEach(line => said.add(line.textContent))).observe(document.body, { childList: true, subtree: true, characterData: true });
  });
  await button(t("approvals.leave.otherDaysSend")).press("Enter");
  await element(page.getByText(t("approvals.leave.otherDaysAsked"), { exact: true })).toBeVisible();
  expect(sent).toEqual([{ expected_version: 4, start_date: "2098-12-29", end_date: "2098-12-30", message: "The line is short" }]);
  // The form closed, focus is at the decision, and approving is still open; asking again is not.
  await element(button(t("approvals.leave.otherDaysSend"))).toHaveCount(0);
  await element(button(t("approvals.leave.otherDays"))).toHaveCount(0);
  await element(button(commitLabel({ kind: "entityRecord", mode: "approve" }))).toBeEnabled();
  expect(await page.evaluate(() => [...(window as { said?: Set<string> }).said!])).toEqual([t("approvals.leave.otherDaysSent")]);
  expect(await page.evaluate(() => document.activeElement?.tagName)).toMatch(/^H\d$/);
}, 60_000);

test("neither a day nor a message is needed, and the form is accessible on a phone", async () => {
  await page.setViewportSize({ width: 390, height: 844 });
  const sent = await open();
  await button(t("approvals.leave.otherDays")).click();
  expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await button(t("approvals.leave.otherDaysSend")).click();
  await element(page.getByText(t("approvals.leave.otherDaysAsked"), { exact: true })).toBeVisible();
  expect(sent).toEqual([{ expected_version: 4 }]);
  await page.setViewportSize({ width: 1280, height: 800 });
}, 60_000);

test("where nobody would be left on duty both ways to other days stand beside approving", async () => {
  await open({ my_actions: { ...served.my_actions, time_change: { available: true, on_duty: 0 } } });
  await element(button(t("approvals.leave.timeChange"))).toBeVisible();
  await element(button(t("approvals.leave.otherDays"))).toBeVisible();
  // One that has begun, or whose applicant could not answer, offers no question.
  await open({ my_actions: { ...served.my_actions, ask_other_days: false } });
  await element(button(t("approvals.leave.otherDays"))).toHaveCount(0);
}, 60_000);

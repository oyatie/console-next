// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { AxeBuilder } from "@axe-core/playwright";
import { loadCatalog, t, type MessageId } from "@console/i18n";
import type { Route } from "@playwright/test";
import { startFixtureServer, type Page, dropRoutes } from "../../../lib/browser-test";
import { leaveText } from "../../../lib/leave-text";
import { commitLabel } from "../../../ui/composer/actions";

const [fixture] = Object.values(import.meta.glob<string>("./approval-decision.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let harness: Awaited<ReturnType<typeof startFixtureServer>>;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  harness = await startFixtureServer("leave-next");
  page = harness.page;
  // The page's own time moves only where a test moves it, so a busy machine changes nothing here.
  await page.clock.install({ time: new Date("2026-12-18T09:00:00+09:00") });
}, 60_000);
afterAll(async () => { await harness?.close(); });

const NAMES = ["Avery One", "Blair Two", "Casey Three"];
/** A waiting request as the API serves it; the balance is short, so every decision there is can be made. */
const request = (index: number) => {
  const day = `2026-12-2${index + 1}`;
  return {
    id: `leave:${index}`, box: "pending", title: NAMES[index], summary: "", document_no: `LV-2026-12-${index}`, source: { key: "leave" }, status: { key: "IN_APPROVAL" },
    requester: { id: `account-${index}`, name: NAMES[index] }, requested_at: "2026-12-07T01:00:00Z", facts: [], body: [], route: [], viewer: null,
    revision: 1, fingerprint: `leave-${index}-r1`, consequence: "final", opinion_max: 998,
    my_actions: { kind: "approve", step_up_required: false, time_change: { available: false, on_duty: 9 }, send_back: { reject: true } },
    leave: {
      leave_type: "annual", partial_day_period: null, start_date: day, end_date: day, workplace: "Plant", unit: "Line", charge_units: "1.000000", remaining_units: "9.000000", remaining_after_units: "8.000000",
      unit_headcount: 10, others_away: 0, days: [{ date: day, scheduled_minutes: 480, charge_units: "1.000000", others_away: 0 }],
      // Enough of them that a phone has to scroll to the decision.
      others: Array.from({ length: 12 }, (_, other) => ({ name: `Teammate ${other}`, leave_type: "annual", partial_day_period: null, start_date: day, end_date: day, status: "approved" })),
    },
  };
};
/** The request as its applicant's name and its leave name it. */
const titled = (index: number) => `${NAMES[index]} · ${leaveText(request(index).leave)}`;
const RECORDED = { APPROVE: "APPROVED", REJECT: "REJECTED", RETURN: "RETURNED" } as const;

/**
 * Opens the inbox on three waiting requests, the first of them open; `sent` lists what has been decided. A test can
 * answer a read or a decision of its own: whatever `answer` takes on is not recorded.
 */
async function open(answer: (route: Route, id: string) => Promise<void> | undefined = () => undefined, viewport = { width: 1440, height: 900 }) {
  await page.setViewportSize(viewport);
  const sent: [string, string][] = [];
  const decided = (id: string) => sent.find(([at]) => at === id)?.[1];
  const waiting = () => NAMES.map((_, index) => request(index)).filter(({ id }) => !decided(id));
  await dropRoutes(page);
  await page.route("**/approval-decision-test*", route => route.fulfill({ contentType: "text/html", body: `<!doctype html><html lang="ko"><title>Leave</title><main id="root"></main><script type="module" src="${fixture}"></script></html>` }));
  await page.route(url => url.pathname === "/api/v1/release-toggles", route => route.fulfill({ json: { enabled: ["approvals"] } }));
  await page.route(url => url.pathname === "/api/v1/approvals", route => {
    const items = waiting();
    return route.fulfill({ json: { items, focused: null, counts: { pending: items.length, upcoming: 0, requested: 0, reference: 0, completed: sent.length }, sources: [], next_cursor: null } });
  });
  await page.route(url => /^\/api\/v1\/approvals\/leave/.test(url.pathname), route => {
    const id = decodeURIComponent(new URL(route.request().url()).pathname.split("/")[4]!);
    const document = NAMES.map((_, index) => request(index)).find(at => at.id === id)!;
    const own = answer(route, id);
    if (own) return own;
    if (route.request().method() === "POST") {
      const status = RECORDED[(route.request().postDataJSON() as { decision: keyof typeof RECORDED }).decision];
      sent.push([id, status]);
      return route.fulfill({ json: { decision: status, status } });
    }
    return route.fulfill({ json: decided(id) ? { ...document, status: { key: decided(id) }, my_actions: { kind: "none" } } : document });
  });
  await page.goto(`${harness.url}approval-decision-test?host=console-auto`);
  // A phone shows the list alone until a request is chosen.
  if (viewport.width < 600) {
    await reached(() => row(0).count());
    await row(0).click();
  }
  await reached(() => pane().filter({ hasText: NAMES[0]! }).filter({ has: approve() }).count());
  return sent;
}
const pane = () => page.getByRole("complementary", { name: t("approvals.document.title"), exact: true });
const approve = () => page.getByRole("button", { name: commitLabel({ kind: "entityRecord", mode: "approve" }), exact: true });
const button = (id: MessageId) => pane().getByRole("button", { name: t(id), exact: true });
const row = (index: number) => page.locator(`tbody tr[data-id="leave:${index}"]`);
const announced = () => page.locator("body").getAttribute("data-announced");
/** Lets the page's time run, a little at a time, until `check` holds. */
const reached = (check: () => Promise<unknown>) => expect.poll(async () => { await page.clock.runFor(50); return Boolean(await check()); }, { timeout: 20_000, interval: 10 }).toBe(true);
/** The request `index` is open with its decision, a moment ago. */
const opened = (index: number) => reached(async () => await pane().getByText(`LV-2026-12-${index}`).count() > 0 && await approve().count() > 0);
const place = async () => (await approve().boundingBox())!;
const middle = async (at = approve()) => { const { x, y, width, height } = (await at.boundingBox())!; return [x + width / 2, y + height / 2] as const; };
/** The line about the decision before, as it names the request and how it ended. */
const said = (index: number, done: MessageId) => pane().getByText(`${titled(index)} · ${t(done)}`, { exact: true });
/** The decision of the open request, headed by whose it is. */
const decision = (index: number) => pane().getByRole("article", { name: titled(index), exact: true });

test("after an approval the next request opens, and presses where the pointer still stands decide nothing", async () => {
  const sent = await open();
  const before = await place();
  const at = await middle();
  await page.mouse.click(...at);
  await opened(1);
  await element(said(0, "approvals.leave.done.APPROVED")).toBeVisible();
  // The head of the decision comes below the line, not over it, and names the request it decides.
  const line = (await said(0, "approvals.leave.done.APPROVED").boundingBox())!;
  expect((await decision(1).locator("> header").boundingBox())!.y).toBeGreaterThanOrEqual(line.y + line.height);
  expect(await announced()).toBe(`${titled(0)} · ${t("approvals.leave.done.APPROVED")}`);
  // The button is where the pointer still stands, is drawn as not ready and says why, however long or often it is pressed.
  expect(await place()).toEqual(before);
  for (const ms of [0, 1000, 5000, 60_000]) {
    await page.clock.runFor(ms);
    await page.mouse.click(...at);
    await page.mouse.move(at[0] + 3, at[1]);
    await element(approve()).toBeDisabled();
  }
  await element(pane().getByText(t("uiApprovalCard.underPointer"), { exact: true })).toBeVisible();
  const { violations } = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"]).include('[data-pane="record"]').analyze();
  expect(violations.map(v => v.id)).toEqual([]);
  expect(sent).toEqual([["leave:0", "APPROVED"]]);
  // Once the pointer has left the buttons a press is meant for this request, and nothing has moved.
  await page.mouse.move(at[0], at[1] - 200);
  await element(approve()).toBeEnabled();
  expect(await place()).toEqual(before);
  await page.mouse.click(...at);
  await opened(2);
  expect(sent).toEqual([["leave:0", "APPROVED"], ["leave:1", "APPROVED"]]);
  await element(said(1, "approvals.leave.done.APPROVED")).toBeVisible();
  await element(said(0, "approvals.leave.done.APPROVED")).toHaveCount(0);
});

test("a finger, which never leaves by moving, is let through by a touch anywhere else", async () => {
  const sent = await open();
  const session = await page.context().newCDPSession(page);
  const tap = async (x: number, y: number) => {
    await session.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y }] });
    await session.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  };
  const at = await middle();
  await tap(...at);
  await opened(1);
  await tap(...at);
  await page.clock.runFor(5000);
  await tap(...at);
  await page.clock.runFor(100);
  expect(sent).toHaveLength(1);
  await tap(at[0], at[1] - 200);
  await element(approve()).toBeEnabled();
  await tap(...at);
  await opened(2);
  expect(sent).toEqual([["leave:0", "APPROVED"], ["leave:1", "APPROVED"]]);
});

test("from the keyboard the next request takes focus with its name, a held key decides nothing, and its button is the next stop", async () => {
  const sent = await open();
  await approve().focus();
  await page.keyboard.press("Enter");
  await opened(1);
  await element(decision(1).getByRole("heading")).toBeFocused();
  for (let repeat = 0; repeat < 3; repeat++) await page.keyboard.down("Enter");
  await page.keyboard.up("Enter");
  await page.clock.runFor(100);
  expect(sent).toHaveLength(1);
  // Reject and return stand before it.
  for (const next of [button("uiApprovalCard.reject"), button("uiApprovalCard.return"), approve()]) {
    await page.keyboard.press("Tab");
    await element(next).toBeFocused();
  }
  await page.keyboard.press("Enter");
  await opened(2);
  expect(sent).toEqual([["leave:0", "APPROVED"], ["leave:1", "APPROVED"]]);
});

test("a request the person opens answers the pointer at once, again too, and still says what was decided", async () => {
  const sent = await open();
  for (const id of ["uiApprovalCard.return", "uiApprovalCard.return"] as const) await button(id).click();
  await opened(1);
  // Away from the request that opened by itself, and back to it.
  await row(2).click();
  await opened(2);
  await row(1).click();
  await opened(1);
  await element(approve()).toBeEnabled();
  await element(said(0, "approvals.leave.done.RETURNED")).toBeVisible();
  await page.mouse.click(...await middle());
  await reached(async () => sent.length === 2);
  expect(sent[1]).toEqual(["leave:1", "APPROVED"]);
});

test("on a phone the next request opens at its top, with the name of its applicant on screen", async () => {
  const sent = await open(undefined, { width: 390, height: 844 });
  await approve().scrollIntoViewIfNeeded();
  expect(await page.evaluate(() => window.scrollY)).toBeGreaterThan(100);
  await page.mouse.click(...await middle());
  await opened(1);
  expect(sent).toHaveLength(1);
  await element(pane().getByText(titled(1), { exact: true }).first()).toBeInViewport();
  // At the buttons the name stands beside them, whole.
  const head = decision(1).getByRole("heading");
  await approve().scrollIntoViewIfNeeded();
  await element(head).toBeInViewport();
  expect(await head.evaluate(at => at.scrollWidth <= at.clientWidth)).toBe(true);
});

test("a decision refused after the person moved on is said in the list, under its applicant's name", async () => {
  let refuse: () => void = () => {};
  const answered = new Promise<void>(resolve => { refuse = resolve; });
  await open((route, id) => route.request().method() === "POST" && id === "leave:0"
    ? answered.then(() => route.fulfill({ status: 409, json: { error: { code: "leave_balance_insufficient", message: "" } } }))
    : undefined);
  await approve().click();
  await row(2).click();
  await opened(2);
  refuse();
  const alert = page.getByRole("alert").filter({ hasText: t("common.failed.code.leave_balance_insufficient") });
  await reached(() => alert.count());
  await element(alert).toBeVisible();
  await element(pane().getByRole("alert")).toHaveCount(0);
  // Its name leads back to the request, where the decision is made again and the line has done its work.
  await alert.getByRole("link", { name: titled(0), exact: true }).click();
  await opened(0);
  await element(alert).toHaveCount(0);
});

test("a decision whose answer was lost after the person moved on can still be checked", async () => {
  let lost = true;
  let lose: () => void = () => {};
  const answered = new Promise<void>(resolve => { lose = resolve; });
  const sent = await open((route, id) => lost && route.request().method() === "POST" && id === "leave:0"
    ? answered.then(() => { lost = false; return route.fulfill({ status: 502, body: "" }); })
    : undefined);
  await page.route(url => url.pathname.startsWith("/api/v1/requests/"), route => route.fulfill({ status: 404, json: { error: { code: "request_not_found", message: "" } } }));
  await approve().click();
  await row(2).click();
  await opened(2);
  lose();
  const check = page.getByRole("button", { name: t("requestOutcome.check"), exact: true });
  await reached(() => check.count());
  // Going back does not lose it either: the request there does not know of the decision under way.
  await row(0).click();
  await opened(0);
  await check.click();
  await reached(async () => sent.length === 1);
  expect(sent).toEqual([["leave:0", "APPROVED"]]);
  await reached(async () => await check.count() === 0);
});

test("the line about the last decision stands while the next request loads, and when it cannot be read", async () => {
  let fail: () => void = () => {};
  const answered = new Promise<void>(resolve => { fail = resolve; });
  await open((route, id) => route.request().method() === "GET" && id === "leave:1"
    ? answered.then(() => route.fulfill({ status: 500, json: { error: { code: "internal", message: "" } } }))
    : undefined);
  await approve().click();
  const line = said(0, "approvals.leave.done.APPROVED");
  await reached(() => line.count());
  await element(line).toBeVisible();
  fail();
  await reached(() => pane().getByRole("alert").count());
  await element(line).toBeVisible();
});

test("Space held on a row chooses it once", async () => {
  await open();
  await row(1).focus();
  for (let repeat = 0; repeat < 2; repeat++) await page.keyboard.down("Space");
  await page.keyboard.up("Space");
  await element(row(1).getByRole("checkbox")).toBeChecked();
});

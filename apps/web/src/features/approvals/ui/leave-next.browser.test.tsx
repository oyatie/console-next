// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { AxeBuilder } from "@axe-core/playwright";
import { loadCatalog, t, type MessageId } from "@console/i18n";
import { startFixtureServer, type Page, dropRoutes } from "../../../lib/browser-test";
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
      unit_headcount: 10, others_away: 0, days: [{ date: day, scheduled_minutes: 480, charge_units: "1.000000", others_away: 0 }], others: [],
    },
  };
};
const RECORDED = { APPROVE: "APPROVED", REJECT: "REJECTED", RETURN: "RETURNED" } as const;

/** Opens the inbox on three waiting requests, the first of them open; `sent` lists what has been decided. */
async function open() {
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
    if (route.request().method() === "POST") {
      const status = RECORDED[(route.request().postDataJSON() as { decision: keyof typeof RECORDED }).decision];
      sent.push([id, status]);
      return route.fulfill({ json: { decision: status, status } });
    }
    return route.fulfill({ json: decided(id) ? { ...document, status: { key: decided(id) }, my_actions: { kind: "none" } } : document });
  });
  await page.goto(`${harness.url}approval-decision-test?host=console-auto`);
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

test("after an approval the next request opens under the name just approved, and a press meant for the first decides nothing", async () => {
  const sent = await open();
  const before = await place();
  const at = [before.x + before.width / 2, before.y + before.height / 2] as const;
  await page.mouse.click(...at);
  await opened(1);
  const said = `${NAMES[0]} · ${t("leave.status.approved")}`;
  const notice = pane().getByText(said, { exact: true });
  await element(notice).toBeVisible();
  // The head of the decision reaches over the edge of the footer: it leaves the whole line readable.
  expect(await notice.evaluate(line => {
    const { left, top, bottom } = line.getBoundingClientRect();
    return [top + 1, bottom - 1].every(y => document.elementFromPoint(left + 2, y) === line);
  })).toBe(true);
  expect(await announced()).toBe(said);
  // Nothing moved: the button is where the pointer still stands.
  expect(await place()).toEqual(before);
  for (const ms of [0, 1000]) {
    await page.clock.runFor(ms);
    await page.mouse.click(...at);
  }
  await page.clock.runFor(100);
  expect(sent).toEqual([["leave:0", "APPROVED"]]);
  // Once the request has stood there for a while the same press is meant for it.
  await page.clock.runFor(500);
  await page.mouse.click(...at);
  await opened(2);
  expect(sent).toEqual([["leave:0", "APPROVED"], ["leave:1", "APPROVED"]]);
  await element(pane().getByText(`${NAMES[1]} · ${t("leave.status.approved")}`, { exact: true })).toBeVisible();
  await element(pane().getByText(said, { exact: true })).toHaveCount(0);
  const { violations } = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"]).include('[data-pane="record"]').analyze();
  expect(violations.map(v => v.id)).toEqual([]);
});

test("the keyboard waits for nothing: a second Enter is on the next row, and the next button answers at once", async () => {
  const sent = await open();
  await approve().focus();
  await page.keyboard.press("Enter");
  await opened(1);
  await element(row(1)).toBeFocused();
  await page.keyboard.press("Enter");
  await page.clock.runFor(100);
  expect(sent).toHaveLength(1);
  await approve().focus();
  await page.keyboard.press("Enter");
  await opened(2);
  expect(sent).toEqual([["leave:0", "APPROVED"], ["leave:1", "APPROVED"]]);
});

test("a request the person opens answers the pointer at once, and still says who was decided and how", async () => {
  const sent = await open();
  for (const id of ["uiApprovalCard.return", "uiApprovalCard.return"] as const) await button(id).click();
  await reached(async () => sent.length === 1);
  await row(2).click();
  await opened(2);
  await element(pane().getByText(`${NAMES[0]} · ${t("approvals.status.returned")}`, { exact: true })).toBeVisible();
  const { x, y, width, height } = await place();
  await page.mouse.click(x + width / 2, y + height / 2);
  await reached(async () => sent.length === 2);
  expect(sent[1]).toEqual(["leave:2", "APPROVED"]);
});

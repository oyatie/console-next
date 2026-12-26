// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { AxeBuilder } from "@axe-core/playwright";
import { loadCatalog, t } from "@console/i18n";
import { fmtDateShortWeekday } from "@console/i18n/format";
import { dropRoutes, startFixtureServer, type Page } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./other-days-answer.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let harness: Awaited<ReturnType<typeof startFixtureServer>>;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  harness = await startFixtureServer("other-days-answer");
  page = harness.page;
}, 60_000);
afterAll(async () => { await harness?.close(); });

const request = (id: string, other_days?: object) => ({
  id, leave_type: "annual", partial_day_period: null, days: 1, charge_units: "1.000000", start_date: "2098-12-30", end_date: "2098-12-30",
  status: "pending", created_at: "2098-12-01T00:00:00Z", ...(other_days ? { other_days } : {}),
});
const suggestion = { asked_by: "Min Dohyeon", start_date: "2099-01-05", end_date: "2099-01-05", message: "The line is short", kept: false };

/** The person's own leave: `asked` as the approver asked it, beside one already answered and one never asked about. */
async function open(asked: object, refuse?: string) {
  const sent: { path: string; body: Record<string, unknown> | null }[] = [];
  let answered = false;
  await dropRoutes(page);
  await page.route("**/other-days-answer-test*", route => route.fulfill({ contentType: "text/html", body: `<!doctype html><html lang="ko"><title>Leave</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
  await page.route(url => url.pathname === "/api/v2/me/leave", route => route.fulfill({ json: { balance: {}, requests: { items: [...(answered ? [] : [request("one", asked)]), request("two", { ...suggestion, kept: true }), request("three")], next_cursor: null } } }));
  await page.route(url => url.pathname.startsWith("/api/v2/leave/requests/one/"), route => {
    const at = route.request(), { pathname, searchParams } = new URL(at.url());
    if (at.method() === "GET") return route.fulfill({ json: { end_date: searchParams.get("start_date") } });
    sent.push({ path: pathname.split("/").at(-1)!, body: at.postDataJSON() as Record<string, unknown> | null });
    if (refuse) return route.fulfill({ status: 409, json: { error: { code: refuse, message: refuse } } });
    answered = true;
    return pathname.endsWith("/move") ? route.fulfill({ status: 201, json: request("four") }) : route.fulfill({ status: 204 });
  });
  await page.goto(`${harness.url}other-days-answer-test`);
  await button("leave.otherDays.keep").waitFor();
  return sent;
}
const OWN = fmtDateShortWeekday("2098-12-30");
const button = (id: "leave.otherDays.keep" | "leave.otherDays.move") => page.getByRole("button", { name: id === "leave.otherDays.keep" ? t(id, { days: OWN }) : t(id), exact: true });
const day = () => page.getByRole("textbox", { name: t("leave.otherDays.day") });
const said = async (text: string) => {
  await element(page.getByText(text, { exact: true })).toBeVisible();
  await element(button("leave.otherDays.keep")).toHaveCount(0);
  await element(page.locator("#leave-request-title")).toBeFocused();
  expect(await page.locator("body").getAttribute("data-announced")).toBe(text);
};

test("the suggested day is filled in: one press by keyboard moves the request to it", async () => {
  const sent = await open(suggestion);
  await element(page.getByText("Min Dohyeon: The line is short")).toBeVisible();
  // Only the open question is a card, and neither answer is the coloured one.
  await element(button("leave.otherDays.keep")).toHaveCount(1);
  await element(page.locator(".btn--primary")).toHaveCount(0);
  await element(button("leave.otherDays.move")).toBeEnabled();
  await button("leave.otherDays.move").press("Enter");
  await said(t("leave.otherDays.moved", { days: fmtDateShortWeekday("2099-01-05") }));
  expect(sent).toEqual([{ path: "move", body: { idempotency_key: expect.any(String) as string, start_date: "2099-01-05", end_date: "2099-01-05" } }]);
}, 60_000);

test("without a suggestion a day has to be chosen before the request moves, and its own day can be kept", async () => {
  await page.setViewportSize({ width: 390, height: 844 });
  const sent = await open({ asked_by: "Min Dohyeon", kept: false });
  expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await element(page.getByText(t("leave.otherDays.by", { name: "Min Dohyeon" }), { exact: true })).toBeVisible();
  await element(button("leave.otherDays.move")).toBeDisabled();
  await day().fill("2099-01-06");
  await day().press("Enter");
  await element(button("leave.otherDays.move")).toBeEnabled();
  expect(await page.locator("body").getAttribute("data-filed")).toBeNull();
  await button("leave.otherDays.keep").click();
  await said(t("leave.otherDays.kept", { days: OWN }));
  expect(sent).toEqual([{ path: "keep-days", body: null }]);
  await page.setViewportSize({ width: 1280, height: 800 });
}, 60_000);

test("an answer that comes too late is refused in words, and the card stays", async () => {
  await open(suggestion, "leave_other_days_ended");
  await button("leave.otherDays.move").click();
  await element(page.getByText(t("common.failed.code.leave_other_days_ended"))).toBeVisible();
  await element(button("leave.otherDays.keep")).toBeVisible();
}, 60_000);

test("a request taken back after it had moved closes on the list that shows the moved one still waiting", async () => {
  const [old, moved] = [request("one"), { ...request("four"), start_date: "2099-01-05", end_date: "2099-01-05" }];
  let took = false;
  await open(suggestion);
  await page.route("**/api/v1/release-toggles", route => route.fulfill({ json: { enabled: ["leave-approval-grants"] } }));
  await page.route("**/api/v1/users/me", route => route.fulfill({ json: { employee_link_status: "LINKED" } }));
  await page.route(url => url.pathname === "/api/v2/me/leave", async route => {
    // Slow enough that a dialog closing before the list is read again would be seen.
    if (took) await new Promise(done => setTimeout(done, 300));
    await route.fulfill({ json: { balance: { filing_state: "ready" }, requests: { items: took ? [moved, { ...old, status: "withdrawn" }] : [old], next_cursor: null } } });
  });
  await page.route("**/api/v2/leave/requests/one/withdraw", route => { took = true; return route.fulfill({ status: 204 }); });
  await page.goto(`${harness.url}other-days-answer-test?page`);
  const verb = t("composer.verb.withdraw");
  await page.getByRole("button", { name: new RegExp(`^${verb}: `) }).click();
  await page.getByRole("dialog").getByRole("button", { name: verb, exact: true }).click();
  await page.getByRole("dialog").waitFor({ state: "detached" });
  // Read once, without waiting: the moment the dialog is gone.
  expect(await page.getByRole("button", { name: new RegExp(`^${verb}: `) }).evaluateAll(all => all.map(button => button.getAttribute("aria-label")))).toEqual([
    `${verb}: ${t("leave.type.annual")} · ${fmtDateShortWeekday("2099-01-05")}`,
  ]);
}, 60_000);

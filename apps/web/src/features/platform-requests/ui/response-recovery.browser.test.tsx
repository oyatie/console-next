// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { openBrowserTestPage, startHarness } from "../../../lib/browser-test";
import type { RequestEvent } from "../api";
import { requestsHarness } from "./requests.browser-fixture";

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("response-recovery", requestsHarness);
  h.page.setDefaultTimeout(9000);
}, 60_000);
afterAll(async () => { await h?.close(); });

const now = "2026-12-21T00:00:00Z";

test("a lost claim can be confirmed even after it leaves a filtered page", async () => {
  const { page } = h;
  const org = { id: "claim-org", name: "Example", slug: "example", status: "ACTIVE" };
  const position = "9007199254740997";
  const claims: unknown[] = [];
  await page.route("**/api/platform/orgs", route => route.fulfill({ json: [org] }));
  await page.route("**/api/platform/requests/waiting*", route => {
    if (route.request().method() === "PUT") {
      claims.push(route.request().postDataJSON());
      if (claims.length === 1) return route.abort("failed");
      // The server answers an exact repeat with the claim it already recorded.
      return route.fulfill({ json: { position, assignment_version: 1, claimed: true } });
    }
    const query = new URL(route.request().url()).searchParams;
    const visible = !claims.length || !query.has("assignment");
    const item = { org_id: org.id, request_id: "claim-request", position, waiting_since: now, wait_minutes: 10,
      assignment: claims.length ? "MINE" : "AVAILABLE", assignment_version: Math.min(claims.length, 1) };
    return route.fulfill({ json: { items: visible ? [item] : [], after: null } });
  });
  await openBrowserTestPage(page, h.url + "?operator", page.locator("#account"));
  await page.locator("#account").click();
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  await button(t("cases.queue")).click();
  await page.getByLabel(t("cases.ownership"), { exact: true }).selectOption("AVAILABLE");
  await button(t("cases.claim")).click();
  await button(t("requestOutcome.check")).click();
  await expect(page.getByText(t("cases.noMatches"))).toBeVisible();
  const claim = { org_id: org.id, request_id: "claim-request", position, expected_version: 0, claim: true };
  expect(claims).toEqual([claim, claim]);
  await button(t("cases.clearFilters")).click();
  await expect(page.getByRole("article").getByText(t("cases.handling"))).toBeVisible();
});

test("an operator can confirm a lost feature decision and the sender sees the outcome on the latest message", async () => {
  const { page } = h;
  const org = { id: "decision", slug: "updates", name: "Updates", status: "ACTIVE" };
  const receipt = "mobile-request";
  await page.route("**/api/platform/orgs", route => route.fulfill({ json: [org] }));
  await page.route("**/api/platform/requests/waiting*", route => route.fulfill({ json: {
    items: [{ org_id: org.id, request_id: receipt, waiting_since: now }], after: null,
  } }));
  const events: RequestEvent[] = [{
    id: receipt, request_id: receipt, category: "FEATURE", action: "OPEN", vendor: false, revision: 1,
    disposition: null, last_disposition: null, message: "Add a mobile shortcut", created_at: now, redacted: false,
  }];
  await page.route(url => url.pathname === "/api/platform/requests", route => {
    if (route.request().method() === "GET") return route.fulfill({ json: { items: events, before: null } });
    const body = route.request().postDataJSON();
    events.unshift({ ...body, revision: body.expected_revision + 1, vendor: true, last_disposition: body.disposition, created_at: now, redacted: false });
    return route.abort("failed");
  });
  await page.setViewportSize({ width: 390, height: 844 });
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const account = page.locator("#account");
  await openBrowserTestPage(page, h.url + "?operator", account);
  await account.click();
  await button(t("cases.queue")).click();
  await button(t("cases.view")).click();
  await page.getByLabel(t("cases.decision")).selectOption("PLANNED");
  await expect(button(t("cases.waiting"))).toBeDisabled();
  await page.locator("textarea").fill("We plan to support this on mobile.");
  await button(t("cases.reply")).click();
  await button(t("requestOutcome.check")).click();
  await expect(page.getByText(t("cases.recordedDecision", { decision: t("cases.planned") }))).toBeVisible();
  expect(events).toHaveLength(2);
  expect(events[0]?.disposition).toBe("PLANNED");
  const followUp = { ...events[1], id: "new", action: "REPLY", revision: 3, last_disposition: "PLANNED" };
  await page.route(url => url.pathname === "/api/v1/tenant/platform-requests", route =>
    route.fulfill({ json: { items: [followUp], before: null } }));
  await openBrowserTestPage(page, h.url, account);
  await account.click();
  await button(t("cases.title")).click();
  await expect(page.getByText(t("cases.lastDecision", { decision: t("cases.planned") }))).toBeVisible();
  await button(t("cases.view")).click();
  await expect(page.getByLabel(t("cases.decision"))).toHaveCount(0);
  await expect(page.locator("textarea")).toBeVisible();
});

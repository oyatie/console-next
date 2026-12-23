// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { startFixtureServer, type Page } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./approval-decision.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let harness: Awaited<ReturnType<typeof startFixtureServer>>;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  harness = await startFixtureServer("sole-holder-approval");
  page = harness.page;
}, 60_000);
afterAll(async () => { await harness?.close(); });

const offer = (selfReceipt: boolean) => ({ payload_hash: "a".repeat(64), notice_count: 1, review_due_at: "2027-01-21", self_receipt: selfReceipt });
// A payroll run its only approver submitted: the server offers the solo approval and nothing else.
const served = (selfReceipt: boolean) => ({
  id: "approval-1", box: "requested", title: "December payroll", summary: "", document_no: "PAY-2026-12",
  source: { key: "payroll" }, status: { key: "IN_APPROVAL" }, requester: { id: "account-1", name: "Kim Owner" },
  requested_at: "2026-12-22T01:00:00Z", facts: [], body: [], route: [{ id: "step-1", role_key: "approver", assignee: "Kim Owner", state: "current" }],
  viewer: { kind: "payroll_run", id: "run-1" }, revision: 1, fingerprint: "sha256:run-1-r1", consequence: "final", opinion_max: 0,
  my_actions: { kind: "approve", step_up_required: true, sole_holder: offer(selfReceipt) },
});

/** What the page sent: the step-up start and the decision, as posted. */
const sent: { start?: { binding?: Record<string, unknown> }; decision?: Record<string, unknown> } = {};

async function open(selfReceipt: boolean, actions?: object) {
  let decided = false;
  delete sent.start;
  delete sent.decision;
  await page.unrouteAll({ behavior: "ignoreErrors" });
  await page.route("**/approval-decision-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="ko"><title>Solo approval</title><main id="root"></main><script type="module" src="${fixture}"></script></html>` }));
  await page.route(url => url.pathname === "/api/v1/release-toggles", route => route.fulfill({ json: { enabled: ["approvals"] } }));
  await page.route(url => url.pathname === "/api/v1/approvals/approval-1", route => route.fulfill({ json: decided
    ? { ...served(selfReceipt), status: { key: "APPROVED" }, route: [], my_actions: { kind: "none" } }
    : { ...served(selfReceipt), ...(actions && { my_actions: actions }) } }));
  await page.route(url => url.pathname === "/api/v1/auth/passkey/step-up/start", route => {
    sent.start = route.request().postDataJSON() as typeof sent.start;
    return route.fulfill({ json: { ceremony_id: "ceremony-1", challenge: { publicKey: { challenge: "c2luZ2xl", allowCredentials: [] } } } });
  });
  await page.route(url => url.pathname === "/api/v1/approvals/approval-1/decision", async route => {
    sent.decision = route.request().postDataJSON() as Record<string, unknown>;
    decided = true;
    await route.fulfill({ json: { decision: "APPROVED", status: "APPROVED" } });
  });
  await page.goto(`${harness.url}approval-decision-test?host=page&passkey`);
}

test("after a solo approval the panel keeps its receipt, not a line saying the decision is gone, and says it once", async () => {
  await open(false);
  await page.getByRole("button", { name: t("approvals.sole.open"), exact: true }).click();
  await page.getByRole("checkbox", { name: t("approvals.sole.acknowledge", { count: 1 }) }).press("Space");
  await page.getByRole("button", { name: t("uiOverrideSheet.stepUp", { action: t("approvals.sole.approve") }), exact: true }).click();
  await element(page.getByRole("status").filter({ hasText: t("approvals.sole.recorded") })).toBeVisible();
  await element(page.getByText(t("approvals.viewer.unavailable"))).toHaveCount(0);
  expect(await page.locator("body").getAttribute("data-announced")).toBe(t("approvals.sole.recorded"));
  // The passkey binds the offer on the source record, and the decision carries it with the acknowledgement.
  expect(sent.start?.binding).toMatchObject({ action_kind: "EXCEPTION_DECIDE", object_id: "approval-1", payload_hash: "a".repeat(64) });
  expect(sent.decision).toMatchObject({ decision: "APPROVE", seen_fingerprint: "sha256:run-1-r1", sole_holder_acknowledged: true });
  expect(sent.decision?.sole_holder_step_up).toMatchObject({ binding: { action_kind: "EXCEPTION_DECIDE", payload_hash: "a".repeat(64) } });
});

test("with nobody else to read the notice, the sheet says the copy is the approver's own", async () => {
  await open(true);
  await page.getByRole("button", { name: t("approvals.sole.open"), exact: true }).click();
  await element(page.getByRole("checkbox", { name: t("approvals.sole.acknowledgeSelf") })).toBeVisible();
  await element(page.getByText(t("approvals.sole.reviewSelf", { at: fmtDate("2027-01-21") }))).toBeVisible();
  await element(page.getByText(t("approvals.sole.acknowledge", { count: 1 }))).toHaveCount(0);
});

test("another holder who has not linked their account is named, and no solo approval is offered", async () => {
  await open(false, { kind: "none", link_requests: [{ id: "account-2", name: "Lee Second" }] });
  await element(page.getByText(t("approvals.sole.askToLink", { names: "Lee Second" }))).toBeVisible();
  await element(page.getByRole("button", { name: t("approvals.sole.open"), exact: true })).toHaveCount(0);
});

// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { startFixtureServer, dropRoutes, type Page } from "../../../lib/browser-test";
import { commitLabel } from "../../../ui/composer/actions";

const [fixture] = Object.values(import.meta.glob<string>("./approval-decision.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let harness: Awaited<ReturnType<typeof startFixtureServer>>;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  harness = await startFixtureServer("approval-busy");
  page = harness.page;
}, 60_000);
afterAll(async () => { await harness?.close(); });

const served = {
  id: "approval-1", box: "pending", title: "Payroll run", summary: "One month", document_no: "AP-2026-001",
  source: { key: "payroll" }, status: { key: "IN_APPROVAL" }, requester: { id: "account-1", name: "Kim Drafter", role: "HR" },
  requested_at: "2026-11-03T01:00:00Z", facts: [], body: [], route: [{ id: "approve", role_key: "executive", assignee: "Park Approver", state: "current" }],
  viewer: { kind: "org_change", id: "change-1" }, revision: 1, fingerprint: "sha256:approval-1-r1", consequence: "final", opinion_max: 998,
  my_actions: { kind: "approve", return: { consequence: "back_to_drafter", reason_domain: "approval_return" }, reject: { consequence: "request_ends", reason_domain: "org_change_reject" } },
};
const button = (name: string) => page.getByRole("button", { name, exact: true });

test.each([
  ["APPROVED", undefined, "approvals.receipt.approvedFinal"],
  ["REJECTED", "uiApprovalCard.reject", "approvals.receipt.rejected"],
  ["RETURNED", "uiApprovalCard.return", "approvals.receipt.returned"],
] as const)("%s, refused because the month is being worked on: it says so, does not call the document changed, and can be sent again", async (status, label, receipt) => {
  const name = label ? t(label) : commitLabel({ kind: "entityRecord", mode: "approve" });
  let sent = 0;
  const document = () => sent > 1 ? { ...served, status: { key: status }, my_actions: { kind: "none" } } : served;
  await dropRoutes(page);
  await page.route("**/approval-busy-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="ko"><title>Approvals</title><main id="root"></main><script type="module" src="${fixture}"></script></html>` }));
  await page.route(url => url.pathname === "/api/v1/release-toggles", route => route.fulfill({ json: { enabled: ["approvals", "approvals-return-bulk-print"] } }));
  await page.route(url => url.pathname === "/api/v1/reason-codes", route => route.fulfill({ json: { items: [{ code: "POLICY_VIOLATION", system: true, requires_note: false, involuntary: false, notice_required: false, active: true, label_ko: null, label_en: null }] } }));
  await page.route(url => url.pathname === "/api/v1/approvals/approval-1", route => route.fulfill({ json: document() }));
  await page.route(url => url.pathname === "/api/v1/approvals/approval-1/decision", route => {
    sent += 1;
    return route.fulfill(sent === 1
      ? { status: 503, headers: { "retry-after": "5" }, json: { error: { code: "payroll_busy", message: "service temporarily unavailable" } } }
      : { json: { decision: status, status } });
  });
  await page.goto(`${harness.url}approval-busy-test`);
  await button(name).click();
  if (label) {
    await page.getByRole("radio").first().focus();
    await page.keyboard.press("Space");
    await button(name).click();
  }
  await element(page.getByRole("alert")).toContainText(`${t("common.failed.code.payroll_busy")} ${t("common.failed.retryAfter", { seconds: "5" })}`);
  await element(page.getByText(t("approvals.viewer.changed"))).toHaveCount(0);
  await button(name).click();
  await element(page.getByRole("status").filter({ hasText: t(receipt) })).toBeVisible();
  expect(sent).toBe(2);
});

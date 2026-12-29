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
  harness = await startFixtureServer("approval-settled");
  page = harness.page;
}, 60_000);
afterAll(async () => { await harness?.close(); });

const served = {
  id: "approval-1", box: "pending", title: "Sales reorganisation", summary: "One team", document_no: "AP-2026-001",
  source: { key: "org_change" }, status: { key: "IN_APPROVAL" }, requester: { id: "account-1", name: "Kim Drafter", role: "HR" },
  requested_at: "2026-11-03T01:00:00Z", facts: [], body: [], route: [{ id: "approve", role_key: "executive", assignee: "Park Approver", state: "current" }],
  viewer: { kind: "org_change", id: "change-1" }, revision: 1, fingerprint: "sha256:approval-1-r1", consequence: "final", opinion_max: 998,
  my_actions: { kind: "approve", return: { consequence: "back_to_drafter", reason_domain: "approval_return" }, reject: { consequence: "request_ends", reason_domain: "org_change_reject" } },
};

/** What the server records for each decision, and the receipt it leaves. */
const RECORDED = { APPROVE: ["APPROVED", "approvals.receipt.approvedFinal"], REJECT: ["REJECTED", "approvals.receipt.rejected"], RETURN: ["RETURNED", "approvals.receipt.returned"] } as const;
type Decision = keyof typeof RECORDED;

/** Opens the inbox on a server whose reads after the decision wait for `release`. */
async function open() {
  let decided = false;
  let release = () => {};
  const held = new Promise<void>(resolve => { release = resolve; });
  const document = () => decided ? { ...served, box: "completed", status: { key: "APPROVED" }, route: [{ ...served.route[0], state: "done" }], my_actions: { kind: "none" } } : served;
  await dropRoutes(page);
  await page.route("**/approval-settled-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="ko"><title>Approvals</title><main id="root"></main><script type="module" src="${fixture}"></script></html>` }));
  await page.route(url => url.pathname === "/api/v1/release-toggles", route => route.fulfill({ json: { enabled: ["approvals", "approvals-return-bulk-print"] } }));
  await page.route(url => url.pathname === "/api/v1/reason-codes", route => route.fulfill({ json: { items: [{ code: "POLICY_VIOLATION", system: true, requires_note: false, involuntary: false, notice_required: false, active: true, label_ko: null, label_en: null }] } }));
  await page.route(url => url.pathname === "/api/v1/approvals/approval-1", async route => { if (decided) await held; await route.fulfill({ json: document() }); });
  await page.route(url => url.pathname === "/api/v1/approvals", async route => {
    if (decided) await held;
    const items = decided ? [] : [document()];
    await route.fulfill({ json: { items, focused: null, counts: { pending: items.length, upcoming: 0, requested: 0, reference: 0, completed: 0 }, sources: [], next_cursor: null } });
  });
  await page.route(url => url.pathname === "/api/v1/approvals/approval-1/decision", async route => {
    decided = true;
    const [status] = RECORDED[(route.request().postDataJSON() as { decision: Decision }).decision];
    await route.fulfill({ json: { decision: status, status } });
  });
  await page.route(url => url.pathname === "/api/v1/approvals/bulk-decision", async route => { decided = true; await route.fulfill({ json: { results: [{ id: "approval-1", status: "DECIDED" }] } }); });
  await page.goto(`${harness.url}approval-settled-test?host=console`);
  await page.getByRole("button", { name: commitLabel({ kind: "entityRecord", mode: "approve" }), exact: true }).waitFor();
  return release;
}

const alone = () => page.getByRole("button", { name: commitLabel({ kind: "entityRecord", mode: "approve" }), exact: true }).click();
const together = async () => {
  await page.getByRole("checkbox").last().check();
  await page.getByRole("button", { name: t("approvals.bulk.approve"), exact: true }).click();
};

test.each([
  ["one approval", alone, () => t("approvals.receipt.approvedFinal")],
  ["a bulk approval", together, () => t("approvals.bulk.receipt", { decided: 1, refused: 0 })],
])("%s shows its receipt only together with the document's new state", async (_, decide, said) => {
  const release = await open();
  const receipt = page.getByRole("status").filter({ hasText: said() });
  const waiting = page.getByText(t("enum.orgChangeStatus.IN_APPROVAL"), { exact: true });
  await element(waiting.first()).toBeVisible();
  const read = page.waitForRequest(request => new URL(request.url()).pathname === "/api/v1/approvals");
  await decide();
  await read;
  await element(receipt).toHaveCount(0);
  // At the moment the receipt is first drawn, nothing beside it may still say that the document waits.
  await page.evaluate(([line, old]) => {
    new MutationObserver((_records, observer) => {
      const text = document.body.innerText;
      if (!text.includes(line!)) return;
      observer.disconnect();
      document.title = text.includes(old!) ? "still waiting" : "settled";
    }).observe(document.body, { childList: true, subtree: true, characterData: true });
  }, [said(), t("enum.orgChangeStatus.IN_APPROVAL")]);
  release();
  await element(receipt).toBeVisible();
  expect(await page.title()).toBe("settled");
});

test.each([
  ["APPROVE", undefined],
  ["REJECT", "uiApprovalCard.reject"],
  ["RETURN", "uiApprovalCard.return"],
] as const)("%s, refused because the month is being worked on: it says so, does not call the document changed, and can be sent again", async (decision, form) => {
  (await open())();
  let sent = 0;
  await page.route(url => url.pathname === "/api/v1/approvals/approval-1/decision", route => {
    sent += 1;
    return sent > 1 ? route.fallback() : route.fulfill({ status: 503, headers: { "retry-after": "5" }, json: { error: { code: "payroll_busy", message: "service temporarily unavailable" } } });
  });
  const commit = () => form ? page.getByRole("button", { name: t(form), exact: true }).click() : alone();
  await commit();
  if (form) {
    await page.getByRole("radio").first().focus();
    await page.keyboard.press("Space");
    await commit();
  }
  await element(page.getByRole("alert")).toContainText(`${t("common.failed.code.payroll_busy")} ${t("common.failed.retryAfter", { seconds: "5" })}`);
  await element(page.getByText(t("approvals.viewer.changed"))).toHaveCount(0);
  await commit();
  await element(page.getByRole("status").filter({ hasText: t(RECORDED[decision][1]) })).toBeVisible();
  expect(sent).toBe(2);
});

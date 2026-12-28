// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { startFixtureServer, type Page, dropRoutes } from "../../../lib/browser-test";
import { commitLabel } from "../../../ui/composer/actions";

const [fixture] = Object.values(import.meta.glob<string>("./approval-decision.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let harness: Awaited<ReturnType<typeof startFixtureServer>>;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  harness = await startFixtureServer("approvals-ticks");
  page = harness.page;
}, 60_000);
afterAll(async () => { await harness?.close(); });

const paper = (id: string, title: string, revision = 1) => ({
  id, box: "pending", title, summary: "", document_no: `AP-${id}`, source: { key: "org_change" }, status: { key: "IN_APPROVAL" }, requester: null,
  requested_at: "2026-11-03T01:00:00Z", facts: [], body: [], route: [], viewer: { kind: "org_change", id }, revision, submission: revision, fingerprint: `sha256:${id}-r${revision}`,
  consequence: "final", opinion_max: 998, my_actions: { kind: "approve", return: { consequence: "back_to_drafter", reason_domain: "approval_return" }, reject: { consequence: "request_ends", reason_domain: "org_change_reject" } },
});
const first = "Sales reorganisation", second = "Purchase request";
type Sent = { id: string; revision: number }[];

/** The pending box of the Console inbox with two documents, the first one open. `change` serves that one changed. */
async function open(decide: (items: Sent, change: () => void) => unknown) {
  let revision = 1;
  const change = () => { revision += 1; };
  const papers = () => [paper("approval-1", first, revision), paper("approval-2", second)];
  await dropRoutes(page);
  await page.route("**/approvals-ticks-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="ko"><title>Approvals</title><main id="root"></main><script type="module" src="${fixture}"></script></html>` }));
  await page.route(url => url.pathname === "/api/v1/release-toggles", route => route.fulfill({ json: { enabled: ["approvals", "approvals-return-bulk-print"] } }));
  await page.route(url => url.pathname === "/api/v1/approvals", route => route.fulfill({ json: { items: papers(), focused: null, counts: { pending: 2, upcoming: 0, requested: 0, reference: 0, completed: 0 }, sources: [], next_cursor: null } }));
  for (const at of [0, 1]) await page.route(url => url.pathname === `/api/v1/approvals/approval-${at + 1}`, route => route.fulfill({ json: papers()[at] }));
  await page.route(url => url.pathname === "/api/v1/approvals/bulk-decision", async route =>
    route.fulfill({ json: { results: await decide((route.request().postDataJSON() as { items: Sent }).items, change) } }));
  await page.goto(`${harness.url}approvals-ticks-test?host=console`);
  await page.getByRole("button", { name: commitLabel({ kind: "entityRecord", mode: "approve" }), exact: true }).waitFor();
  return { change };
}
const decided = (items: Sent) => items.map(({ id }) => ({ id, status: "DECIDED" }));
const tick = (title: string) => page.getByRole("checkbox", { name: t("approvals.select.row", { title }), exact: true });
const all = () => page.getByRole("checkbox", { name: t("approvals.select.all"), exact: true });
const press = () => page.getByRole("button", { name: t("approvals.bulk.approve"), exact: true });
const selected = (count: number) => element(page.getByText(t("approvals.bulk.selected", { count }), { exact: true })).toBeVisible();
const receipt = (count: number) => element(page.getByText(t("approvals.bulk.receipt", { decided: count, refused: 0 }), { exact: true })).toBeVisible();
/** Coming back to the tab reads the documents again. */
const readAgain = () => page.evaluate(() => window.dispatchEvent(new Event("visibilitychange")));
const changedLine = () => page.getByText(t("approvals.bulk.refusedItem", { name: "AP-approval-1", reason: t("approvals.viewer.changed") }), { exact: true });

test("a ticked document that changes, before the press or as it is pressed, loses its tick, is named, and is not approved", async () => {
  const sent: Sent[] = [];
  const { change } = await open((items, changed) => {
    if (sent.push(items) < 3) return decided(items);
    changed();
    return items.map(({ id }) => ({ id, status: "REFUSED", error_code: "approval_document_changed" }));
  });
  await all().click();
  await selected(2);
  change();
  await readAgain();
  await selected(1);
  await element(tick(first)).not.toBeChecked();
  await element(changedLine()).toBeVisible();
  await press().click();
  await expect.poll(() => sent).toEqual([[{ id: "approval-2", revision: 1, decision: "APPROVE" }]]);
  // Once answered, the name goes too, like every tick that stood at the press.
  await receipt(1);
  await element(changedLine()).toHaveCount(0);
  // Ticked again after a look, it is approved as it now stands.
  await tick(first).click();
  await press().click();
  await expect.poll(() => sent[1]).toEqual([{ id: "approval-1", revision: 2, decision: "APPROVE" }]);
  // Changed as it is pressed: nothing is ticked any more, so there is nothing to press again.
  await element(tick(first)).not.toBeChecked();
  await tick(first).click();
  await press().click();
  await element(changedLine()).toBeVisible();
  await element(press()).toHaveCount(0);
});

test("a document that waits for this person's next step after a bulk approval is not named as changed", async () => {
  const held = Promise.withResolvers<void>();
  await open(async (items, change) => {
    change();
    // The list is read again while the open document's own read is still under way.
    await page.route(read => read.pathname === "/api/v1/approvals/approval-1", async document => { await held.promise; await document.fallback(); });
    return decided(items);
  });
  await all().click();
  const listed = page.waitForResponse(answer => new URL(answer.url()).pathname === "/api/v1/approvals");
  await press().click();
  await listed;
  await selected(1);
  await element(changedLine()).toHaveCount(0);
  held.resolve();
  await receipt(2);
  await element(changedLine()).toHaveCount(0);
});

test("a document ticked while a bulk approval is on its way stays ticked, and is approved with the next press", async () => {
  const answer = Promise.withResolvers<void>();
  const sent: string[][] = [];
  await open(async items => {
    if (sent.push(items.map(({ id }) => id)) === 1) await answer.promise;
    return decided(items);
  });
  await tick(second).click();
  await press().click();
  await expect.poll(() => sent).toEqual([["approval-2"]]);
  await tick(first).click();
  answer.resolve();
  await receipt(1);
  await element(tick(second)).not.toBeChecked();
  await element(tick(first)).toBeChecked();
  await press().click();
  await expect.poll(() => sent[1]).toEqual(["approval-1"]);
});

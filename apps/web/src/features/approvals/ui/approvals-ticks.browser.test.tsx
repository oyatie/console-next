// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { startFixtureServer } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./approval-decision.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let harness: Awaited<ReturnType<typeof startFixtureServer>>;
beforeAll(async () => {
  await loadCatalog("ko");
  harness = await startFixtureServer("approvals-ticks");
}, 60_000);
afterAll(async () => { await harness?.close(); });

const paper = (id: string, title: string) => ({
  id, box: "pending", title, summary: "", document_no: id, source: { key: "org_change" }, status: { key: "IN_APPROVAL" }, requester: null,
  requested_at: "2026-11-03T01:00:00Z", facts: [], body: [], route: [], viewer: { kind: "org_change", id }, revision: 1, fingerprint: id, my_actions: { kind: "none" },
});
const papers = [paper("approval-1", "Sales reorganisation"), paper("approval-2", "Purchase request")];

test("a document ticked while a bulk approval is on its way stays ticked, and is approved with the next press", async () => {
  const { page } = harness;
  const sent: string[][] = [];
  const answer = Promise.withResolvers<void>();
  await page.route("**/approvals-ticks-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="ko"><title>Approvals</title><main id="root"></main><script type="module" src="${fixture}"></script></html>` }));
  await page.route(url => url.pathname.startsWith("/api/v1/"), async route => {
    const { pathname } = new URL(route.request().url());
    if (pathname === "/api/v1/release-toggles") return route.fulfill({ json: { enabled: ["approvals", "approvals-return-bulk-print"] } });
    if (pathname === "/api/v1/approvals") return route.fulfill({ json: { items: papers, focused: null, counts: { pending: 2, upcoming: 0, requested: 0, reference: 0, completed: 0 }, sources: [], next_cursor: null } });
    if (pathname !== "/api/v1/approvals/bulk-decision") return route.fulfill({ status: 404, json: { error: { code: "not_found", message: "" } } });
    const ids = (route.request().postDataJSON() as { items: { id: string }[] }).items.map(({ id }) => id);
    if (sent.push(ids) === 1) await answer.promise;
    return route.fulfill({ json: { results: ids.map(id => ({ id, status: "DECIDED" })) } });
  });
  await page.goto(`${harness.url}approvals-ticks-test?host=console`);
  const tick = (title: string) => page.getByRole("checkbox", { name: t("approvals.select.row", { title }), exact: true });
  const press = page.getByRole("button", { name: t("approvals.bulk.approve"), exact: true });
  await tick("Purchase request").click();
  await press.click();
  await expect.poll(() => sent).toEqual([["approval-2"]]);
  await tick("Sales reorganisation").click();
  answer.resolve();
  await element(page.getByText(t("approvals.bulk.receipt", { decided: 1, refused: 0 }), { exact: true })).toBeVisible();
  await element(tick("Purchase request")).not.toBeChecked();
  await element(tick("Sales reorganisation")).toBeChecked();
  await press.click();
  await expect.poll(() => sent[1]).toEqual(["approval-1"]);
});

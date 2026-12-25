// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { mountBrowserModule, type MountedGallery } from "../lib/gallery-browser-test";
import { commitLabel } from "../ui/composer/actions";

const run = {
  id: "run-1", box: "pending", title: "Payroll", summary: "Payroll", document_no: "PAY-2026-0012", decision_refusal: null,
  source: { key: "payroll", label: "Payroll" }, status: { key: "IN_APPROVAL" }, requester: { id: "u-1", name: "Lee" },
  requested_at: "2026-11-09T09:00:00+09:00", route: [{ id: "st-1", role_key: "hr", assignee: "Moon", state: "current" }],
  viewer: { kind: "payroll_run", id: "run-1" }, body: [], revision: 1, consequence: "final", opinion_max: 500,
  my_actions: { kind: "approve", reject: { consequence: "request_ends", reason_domain: "payroll_reject" } },
};
let mounted: MountedGallery;
beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "inbox-run-decision-browser-test",
    readySelector: "[data-decision-pane]",
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router';
      import { configure } from '@console/api';
      import { loadCatalog } from '@console/i18n';
      import { ApprovalRunInlineRowActions, ApprovalRunWorklistBody, ApprovalRunWorklistDecisionFooter } from '/apps/web/src/routes/inbox-action-approval.tsx';
      // Submitted again since it was read: the first decision is refused, and the next read brings other figures.
      window.sent = [];
      const run = version => ({ ...${JSON.stringify(run)}, fingerprint: 'fp-' + version, facts: [{ key: 'net', label: 'Net pay', value: version + ',000' }] });
      window.fetch = async (input, init) => {
        const request = new Request(input, init);
        const json = (status, body) => new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
        if (request.method !== 'POST') return json(200, run(window.sent.length ? 2 : 1));
        const { seen_fingerprint } = await request.json();
        window.sent.push(seen_fingerprint);
        return seen_fingerprint === 'fp-2' ? json(200, { decision: 'APPROVED', status: 'APPROVED' }) : json(409, { error: { code: 'approval_document_changed', message: 'changed' } });
      };
      await loadCatalog('ko');
      configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
      const component = () => h('main', null, h('section', null, h(ApprovalRunInlineRowActions, { id: 'run-1', onSelectForReject() {}, onDecided() {} })),
        h(ApprovalRunWorklistBody, { id: 'run-1' }), h(ApprovalRunWorklistDecisionFooter, { id: 'run-1', onDecided() {} }));
      const router = createRouter({ routeTree: createRootRoute({ component }), history: createMemoryHistory({ initialEntries: ['/'] }) });
      createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) }, h(RouterProvider, { router })));
    `,
  });
}, 60_000);
afterAll(async () => { await mounted?.close(); });

const sent = () => mounted.page.evaluate(() => (window as unknown as { sent: string[] }).sent);

test("a run submitted again is not approved by the second press of a double click in the inbox pane", async () => {
  const { page } = mounted;
  const approve = page.locator("[data-decision-pane]").getByRole("button", { name: t("uiWorklist.approve"), exact: true });
  const second = page.evaluate(() => new Promise<void>(done => {
    new MutationObserver((_, seen) => {
      if (!document.body.textContent.includes("2,000")) return;
      seen.disconnect();
      (document.activeElement as HTMLElement).click();
      done();
    }).observe(document.body, { childList: true, subtree: true, characterData: true });
  }));
  await approve.focus();
  await page.keyboard.press("Enter");
  await second;
  await element(approve).toBeFocused();
  await element(approve).toBeEnabled();
  expect(await sent()).toEqual(["fp-1"]);
  await page.keyboard.press("Enter");
  await element.poll(sent).toEqual(["fp-1", "fp-2"]);
});

test("the row of a run submitted again, which shows no figures, leads to the document instead of approving it", async () => {
  const { page } = mounted;
  await page.reload();
  const row = page.locator("section");
  await row.getByRole("button", { name: commitLabel({ kind: "entityRecord", mode: "approve" }), exact: true }).click();
  await element(row.getByRole("link", { name: t("home.decide.review"), exact: true })).toHaveAttribute("href", "/approvals/run-1");
  await element(row.getByRole("button", { name: commitLabel({ kind: "entityRecord", mode: "approve" }), exact: true })).toHaveCount(0);
  expect(await sent()).toEqual(["fp-1"]);
});

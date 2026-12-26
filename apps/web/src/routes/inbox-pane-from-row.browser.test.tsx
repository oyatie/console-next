// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect as element } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import type { inlineDecisionClass } from "../features/home/domain/inline-decide";
import { mountBrowserModule, type MountedGallery } from "../lib/gallery-browser-test";
import { commitLabel } from "../ui/composer/actions";

type DecisionClass = NonNullable<ReturnType<typeof inlineDecisionClass>>;
type Case = { name: string; item: object; button: () => string };
const approve = () => t("uiWorklist.approve");
const acknowledge = () => t("periodLocks.review.acknowledge");
/** Every kind of row the inbox can decide on, and the button its pane must offer. */
const KINDS: Record<DecisionClass, Case[]> = {
  approval: [
    { name: "change", item: { kind: "org_change_approve", links: [{ kind: "org_change", id: "change" }], context: { command: "approve" } }, button: approve },
    { name: "closing change", item: { kind: "org_change_approve", links: [{ kind: "org_change", id: "closing" }], context: { command: "approve" } }, button: approve },
    { name: "approval document", item: { kind: "approval", links: [{ kind: "approval_run", id: "run" }] }, button: approve },
  ],
  effectuate: [{ name: "change to apply", item: { kind: "org_change_apply", links: [{ kind: "org_change", id: "approved" }], context: { command: "effectuate" } }, button: () => t("org.change.effectuate") }],
  unlock_ack: [{ name: "unlock", item: { kind: "period_unlock", links: [{ kind: "period_lock", id: "lock" }], context: { unlock: { exceptionId: "exception" } } }, button: acknowledge }],
  binding_review: [{ name: "account link", item: { kind: "account_binding_review", links: [{ kind: "employee", id: "person" }], context: { command_id: "command" } }, button: () => t("uiOverrideSheet.stepUp", { action: t("people.account.confirmBinding") }) }],
  sole_holder_review: [{ name: "only holder", item: { id: "sole_holder_review:run", kind: "payroll_sole_holder_review", links: [{ kind: "pay_run", id: "run" }] }, button: acknowledge }],
  access_move: [{ name: "access", item: { kind: "access_move", links: [{ kind: "access_move", id: "move" }] }, button: () => commitLabel({ kind: "orgAccess", mode: "assign" }) }],
  passkey: [{ name: "passkey", item: { kind: "account_security", links: [{ kind: "account", id: "account" }] }, button: () => t("account.passkey.add") }],
};
const change = (id: string, op: string, status = "IN_APPROVAL") => ({
  id, version: "1", code: "OC-2026-0002", kind: "REORG", status, target: { kind: "ORG_UNIT", ref: "unit", label: "Platform team" },
  effectiveDate: "2026-12-20", reason: "Team restructure", headcount: 1, siteCount: 0, teamCount: 1, draftedBy: "drafter", createdAt: "2026-12-01T00:10:00Z", updatedAt: "2026-12-01T00:10:00Z",
  proposal: [{ op, orgUnitId: "unit" }], approvalSteps: [{ id: "step-1", stepOrder: 1, roleKey: "hr", decision: "PENDING" }], settlementItems: [], events: [],
});
const answers = {
  "/api/v1/regions": [],
  "/api/v1/branches": [],
  "/api/v1/org-changes/change": change("change", "RENAME_ORG_UNIT"),
  "/api/v1/org-changes/closing": change("closing", "DISSOLVE_ORG_UNIT"),
  "/api/v1/org-changes/approved": change("approved", "RENAME_ORG_UNIT", "APPROVED"),
  "/api/v1/org-changes/closing/access-moves": { version: "1", moves: [] },
  "/api/v1/approvals/run": {
    id: "run", box: "pending", title: "Leave", summary: "Leave", source: { key: "leave", label: "Leave" }, status: { key: "IN_APPROVAL" }, requester: { id: "u-1", name: "Lee" },
    requested_at: "2026-11-09T09:00:00+09:00", route: [], viewer: { kind: "employee", id: "person" }, facts: [], body: [], revision: 1, fingerprint: "fp-1", consequence: "final", opinion_max: 500,
    decision_refusal: null, my_actions: { kind: "approve" },
  },
};

let mounted: MountedGallery;
beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "inbox-pane-from-row-browser-test",
    readySelector: "main",
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router';
      import { configure } from '@console/api';
      import { loadCatalog } from '@console/i18n';
      import { isInlineApprovalDecidable } from '/apps/web/src/features/home/domain/inline-decide.ts';
      import { STALE_TIME_MS } from '/apps/web/src/lib/freshness.ts';
      import { consoleInlineRowAction, consoleRecordBody, consoleRecordFooter, inboxAction } from '/apps/web/src/routes/inbox-action.tsx';
      const answers = ${JSON.stringify(answers)};
      window.fetch = async (input, init) => new Response(JSON.stringify(answers[new URL(new Request(input, init).url).pathname] ?? { items: [] }), { headers: { 'content-type': 'application/json' } });
      await loadCatalog('ko');
      configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
      const none = () => {};
      // As the worklist draws them: a row that can be approved has its own pane, any other repeats its action there.
      const Row = ({ item }) => {
        const [open, setOpen] = useState(false);
        window.openPane = () => setOpen(true);
        const own = isInlineApprovalDecidable(item);
        return h('main', null, h('section', null, own ? consoleInlineRowAction(item, 'x', none, none) : inboxAction(item, 'x')),
          open && h('aside', null, own ? [h('div', { key: 'body' }, consoleRecordBody(item)), consoleRecordFooter(item, 'x', none)] : inboxAction(item, 'x')));
      };
      const root = createRoot(document.getElementById('root'));
      let shown = 0;
      window.show = item => {
        const router = createRouter({ routeTree: createRootRoute({ component: () => h(Row, { item }) }), history: createMemoryHistory({ initialEntries: ['/'] }) });
        const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: STALE_TIME_MS } } });
        root.render(h(QueryClientProvider, { key: ++shown, client }, h(RouterProvider, { router })));
      };
      root.render(h('main', null, 'Ready'));
    `,
  });
}, 60_000);
afterAll(async () => { await mounted?.close(); });

test.each(Object.values(KINDS).flat())("$name: the pane opened from the row offers the decision", async ({ item, button }) => {
  const { page } = mounted;
  await page.evaluate(shown => (window as unknown as { show: (item: object) => void }).show(shown), { id: "item", title: "Synthetic", ref: "", lane: "turn", ...item });
  // The row has read what it needs, and it is still fresh as the pane opens.
  await element(page.locator("section").getByRole("button").last()).toBeEnabled();
  await page.evaluate(() => (window as unknown as { openPane: () => void }).openPane());
  await element(page.locator("aside").getByRole("button", { name: button(), exact: true })).toBeEnabled();
});

// SPDX-License-Identifier: LicenseRef-Proprietary
import { test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { startHarness } from "../../../lib/browser-test";

const DRAFT = "00000000-0000-4000-8000-000000000001";
const code = `
import { createElement as e } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { app } from '/apps/web/src/routes/app.ts';
import { accessRoutes } from '/apps/web/src/routes/access.ts';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const root = createRootRoute();
app.update({ getParentRoute: () => root, beforeLoad: undefined });
const router = createRouter({ routeTree: root.addChildren([app.addChildren([...accessRoutes])]),
  history: createMemoryHistory({ initialEntries: ['/access/policies/${DRAFT}'] }) });
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
createRoot(document.getElementById('root')).render(e(QueryClientProvider, { client }, e(RouterProvider, { router })));
`;

test("a tab left open cannot submit the edit another tab saved until it shows that edit", async () => {
  await loadCatalog("ko");
  const h = await startHarness("policy-draft-submit", code);
  try {
    // The server's one draft: a save moves its version, and a submission naming an older version is refused.
    const draft = { title: "First title", version: 1, status: "draft" };
    const at = () => `2026-12-01T00:00:0${draft.version}Z`;
    const submitted: unknown[] = [];
    const tabs = await h.page.context().browser()!.newContext();
    await tabs.route("**/api/v1/**", route => {
      const request = route.request();
      const { pathname } = new URL(request.url());
      if (pathname === "/api/v1/release-toggles") return route.fulfill({ json: { enabled: [] } });
      if (pathname === "/api/v1/users/me") return route.fulfill({ json: { id: "someone" } });
      if (pathname === "/api/v1/access/me") return route.fulfill({ json: { is_ops: false, entries: ["view", "edit"].map(level => ({
        grant_id: level, domain: "access", level, enforcement: "ENFORCED", scope: { kind: "TENANT" } })) } });
      const path = "/api/v1/policy/drafts/" + DRAFT;
      if (!pathname.startsWith(path)) return route.fulfill({ status: 404, json: { error: { code: "not_found", message: "" } } });
      if (request.method() === "PUT") Object.assign(draft, { title: request.postDataJSON().title, version: draft.version + 1 });
      if (pathname.endsWith("/submit")) {
        const body = request.postDataJSON() as { expected_updated_at?: string } | null;
        submitted.push(body);
        if (body?.expected_updated_at && body.expected_updated_at !== at()) return route.fulfill({ status: 409, json: { error: { code: "conflict", message: "" } } });
        Object.assign(draft, { status: "review_pending", version: draft.version + 1 });
      }
      return route.fulfill({ json: {
        id: DRAFT, draft_key: "hr.example", title: draft.title, generated_policy_text: "permit(principal, action, resource);",
        normalized_row: { effect: "permit", action: "view", resource_type: "employee", conditions: [] },
        validation_status: "valid", validation_errors: [], review_status: draft.status, reviewer_id: null,
        created_by: "author", current_user_contributed: true, created_at: at(), updated_at: at(),
      } });
    });
    const [stale, other] = [await tabs.newPage(), await tabs.newPage()];
    const title = (tab: typeof stale) => tab.getByLabel(t("accessPolicies.form.title"), { exact: false }).first();
    const submit = stale.getByRole("button", { name: t("accessPolicies.draft.submit"), exact: true });
    for (const tab of [stale, other]) {
      await tab.goto(h.url);
      await expect(title(tab)).toHaveValue("First title", { timeout: 15_000 });
    }
    await title(other).fill("Saved in the other tab");
    await other.getByRole("button", { name: t("accessPolicies.draft.save"), exact: true }).click();
    await expect.poll(() => draft.version).toBe(2);

    await submit.click();
    await expect(stale.getByText(t("accessPolicies.condition.stale"))).toBeVisible();
    expect(submitted).toEqual([{ expected_updated_at: "2026-12-01T00:00:01Z" }]);
    expect(draft.status).toBe("draft");
    await expect(submit).toBeDisabled();

    await stale.getByRole("button", { name: t("accessPolicies.condition.reload"), exact: true }).click();
    await expect(title(stale)).toHaveValue("Saved in the other tab");
    await stale.evaluate(text => {
      new MutationObserver(() => { if (document.body.innerText.includes(text)) document.body.dataset.flashed = "true"; })
        .observe(document.body, { subtree: true, childList: true });
    }, t("accessPolicies.condition.stale"));
    await submit.click();
    await expect.poll(() => draft.status).toBe("review_pending");
    expect(submitted[1]).toEqual({ expected_updated_at: "2026-12-01T00:00:02Z" });
    await expect(submit).toBeDisabled();
    // Its own submission moved the version too: that is never reported as someone else's change.
    await expect(stale.getByText(t("accessPolicies.condition.stale"))).toHaveCount(0);
    expect(await stale.evaluate(() => document.body.dataset.flashed)).toBeUndefined();
  } finally {
    await h.close();
  }
}, 60_000);

// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { startHarness, type Page } from "../../../lib/browser-test";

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

let h: Awaited<ReturnType<typeof startHarness>>;
let tabs: readonly [Page, Page];
beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("policy-draft-submit", code);
  const browser = await h.page.context().browser()!.newContext();
  tabs = [await browser.newPage(), await browser.newPage()];
}, 60_000);
afterAll(async () => { await h?.close(); });

/** The server's one draft: a save, a validation and a submission each move its version; a submission naming an older one is refused. */
async function serve(slowReads = 0, status = "draft") {
  const draft = { title: "First title", version: 1, status };
  const at = () => `2026-12-01T00:00:0${draft.version}Z`;
  const submitted: unknown[] = [];
  const reviewed: unknown[] = [];
  const server = tabs[0].context();
  await server.unrouteAll({ behavior: "wait" });
  await server.route("**/api/v1/**", async route => {
    const request = route.request();
    const { pathname } = new URL(request.url());
    if (pathname === "/api/v1/release-toggles") return route.fulfill({ json: { enabled: [] } });
    if (pathname === "/api/v1/users/me") return route.fulfill({ json: { id: "someone" } });
    if (pathname === "/api/v1/access/me") return route.fulfill({ json: { is_ops: false, entries: ["view", "edit"].map(level => ({
      grant_id: level, domain: "access", level, enforcement: "ENFORCED", scope: { kind: "TENANT" } })) } });
    const path = "/api/v1/policy/drafts/" + DRAFT;
    if (!pathname.startsWith(path)) return route.fulfill({ status: 404, json: { error: { code: "not_found", message: "" } } });
    if (request.method() === "PUT") Object.assign(draft, { title: request.postDataJSON().title, version: draft.version + 1 });
    if (pathname.endsWith("/validate")) draft.version += 1;
    if (pathname.endsWith("/submit")) {
      const body = request.postDataJSON() as { expected_updated_at?: string } | null;
      submitted.push(body);
      if (body?.expected_updated_at && body.expected_updated_at !== at()) return route.fulfill({ status: 409, json: { error: { code: "conflict", message: "" } } });
      Object.assign(draft, { status: "review_pending", version: draft.version + 1 });
    }
    if (pathname.endsWith("/review")) reviewed.push(request.postDataJSON());
    if (request.method() === "GET" && draft.version > 1 && slowReads) await new Promise(done => setTimeout(done, slowReads));
    return route.fulfill({ json: {
      id: DRAFT, draft_key: "hr.example", title: draft.title, generated_policy_text: "permit(principal, action, resource);",
      normalized_row: { effect: "permit", action: "view", resource_type: "employee", conditions: [] },
      validation_status: "valid", validation_errors: [], review_status: draft.status, reviewer_id: null,
      created_by: "author", current_user_contributed: status === "draft", created_at: at(), updated_at: at(),
    } });
  });
  for (const tab of tabs) {
    await tab.goto(h.url);
    await expect(title(tab)).toHaveValue("First title", { timeout: 15_000 });
  }
  return { draft, submitted, reviewed };
}
const title = (tab: Page) => tab.getByLabel(t("accessPolicies.form.title"), { exact: false }).first();
const press = (tab: Page, label: Parameters<typeof t>[0]) => tab.getByRole("button", { name: t(label), exact: true });
/** Notices the "changed by someone else" warning even if it shows for one frame. */
const watchForStale = (tab: Page) => tab.evaluate(text => {
  new MutationObserver(() => { if (document.body.innerText.includes(text)) document.body.dataset.flashed = "true"; })
    .observe(document.body, { subtree: true, childList: true });
}, t("accessPolicies.condition.stale"));
const flashed = (tab: Page) => tab.evaluate(() => document.body.dataset.flashed === "true");

test("a tab left open cannot submit the edit another tab saved until it shows that edit", async () => {
  const { draft, submitted } = await serve();
  const [stale, other] = tabs;
  const submit = press(stale, "accessPolicies.draft.submit");
  await title(other).fill("Saved in the other tab");
  await press(other, "accessPolicies.draft.save").click();
  await expect.poll(() => draft.version).toBe(2);

  await submit.click();
  await expect(stale.getByText(t("accessPolicies.condition.stale"))).toBeVisible();
  expect(submitted).toEqual([{ expected_updated_at: "2026-12-01T00:00:01Z" }]);
  expect(draft.status).toBe("draft");
  await expect(submit).toBeDisabled();

  await press(stale, "accessPolicies.condition.reload").click();
  await expect(title(stale)).toHaveValue("Saved in the other tab");
  await watchForStale(stale);
  await submit.click();
  await expect.poll(() => draft.status).toBe("review_pending");
  expect(submitted[1]).toEqual({ expected_updated_at: "2026-12-01T00:00:02Z" });
  await expect(submit).toBeDisabled();
  // Its own submission moved the version too: that is never reported as someone else's change.
  await expect(stale.getByText(t("accessPolicies.condition.stale"))).toHaveCount(0);
  expect(await flashed(stale)).toBe(false);
}, 60_000);

test("submitting right after validating waits for the version that validation made", async () => {
  const { draft, submitted } = await serve(500);
  const [tab] = tabs;
  const validated = tab.waitForResponse(response => response.url().endsWith("/validate"));
  await press(tab, "accessPolicies.draft.validate").click();
  await validated;
  await press(tab, "accessPolicies.draft.submit").click();
  await expect.poll(() => submitted).toEqual([{ expected_updated_at: "2026-12-01T00:00:02Z" }]);
  expect(draft.status).toBe("review_pending");
}, 60_000);

test("a review note typed before validating is kept, unless someone else changed the draft", async () => {
  const { draft, reviewed } = await serve(0, "review_pending");
  const [tab, other] = tabs;
  const note = tab.getByLabel(t("accessPolicies.draft.reviewNote"), { exact: false });
  const validate = async () => {
    const validated = tab.waitForResponse(response => response.url().endsWith("/validate"));
    await press(tab, "accessPolicies.draft.validate").click();
    await validated;
  };
  await note.fill("Checked with the branch");
  await watchForStale(tab);
  await validate();
  await expect(press(tab, "accessPolicies.draft.approve")).toBeEnabled();
  expect(await flashed(tab)).toBe(false);
  await expect(note).toHaveValue("Checked with the branch");

  await title(other).fill("Edited by the author");
  await press(other, "accessPolicies.draft.save").click();
  await expect.poll(() => draft.title).toBe("Edited by the author");
  await validate();
  // The note is about the draft on screen, so it never moves on to an edit the reviewer has not seen.
  await expect(tab.getByText(t("accessPolicies.condition.stale"))).toBeVisible();
  await expect(press(tab, "accessPolicies.draft.approve")).toBeDisabled();
  await expect(note).toHaveValue("Checked with the branch");

  await press(tab, "accessPolicies.condition.reload").click();
  await expect(title(tab)).toHaveValue("Edited by the author");
  await note.fill("Checked again");
  await validate();
  await press(tab, "accessPolicies.draft.approve").click();
  await expect.poll(() => reviewed).toEqual([{ decision: "approve", note: "Checked again", expected_updated_at: `2026-12-01T00:00:0${draft.version}Z` }]);
}, 60_000);

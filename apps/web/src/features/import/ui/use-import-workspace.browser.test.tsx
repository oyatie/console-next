// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog } from "@console/i18n";
import { openBrowserTestPage, startHarness } from "../../../lib/browser-test";

// The job the import follows has its run in the address from the moment its progress is drawn. A reload at any point
// after that reads the run from the server, even if this browser's kept job was cleared as the job finished.
const HARNESS_CODE = `
import { createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createHashHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from '@tanstack/react-router';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { useImportWorkspace } from '/apps/web/src/features/import/ui/use-import-workspace.ts';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
function Page() {
  const w = useImportWorkspace();
  window.ws = w;
  return createElement('main', null,
    createElement('p', { id: 'step' }, w.step),
    createElement('button', { type: 'button', onClick: () => w.setJobRun('run-1') }, 'follow'));
}
const root = createRootRoute({ component: Outlet });
const app = createRoute({ getParentRoute: () => root, id: 'app', component: Outlet });
const page = createRoute({ getParentRoute: () => app, path: '/people/import', validateSearch: (s) => s, component: Page });
const router = createRouter({ routeTree: root.addChildren([app.addChildren([page])]), history: createHashHistory() });
createRoot(document.getElementById('root')).render(
  createElement(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) },
    createElement(RouterProvider, { router })));
`;

let h: Awaited<ReturnType<typeof startHarness>>;

beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("import-workspace", HARNESS_CODE);
}, 60_000);

afterAll(() => h?.close());

test("the followed job's run is in the address when its progress is first drawn, and a reload re-attaches by it", async () => {
  await h.page.route("**/api/v1/**", (r) => r.fulfill({ status: 404, json: { code: "not_found", message: "not found" } }));
  await openBrowserTestPage(h.page, `${h.url}#/people/import`, h.page.locator("#step"));
  await expect(h.page.locator("#step")).toHaveText("upload");
  // The address as the task that first draws the job step ends (its microtasks included): a reload can come no sooner.
  await h.page.evaluate(() => {
    const step = document.getElementById("step")!;
    new MutationObserver((_, o) => {
      if (step.textContent !== "job") return;
      o.disconnect();
      queueMicrotask(() => (document.body.dataset.addressAtJob = location.hash));
    }).observe(step, { childList: true, characterData: true, subtree: true });
  });
  await h.page.getByRole("button", { name: "follow" }).click();
  await expect(h.page.locator("#step")).toHaveText("job");
  expect(await h.page.locator("body").getAttribute("data-address-at-job")).toContain("run=run-1");
  await h.page.reload();
  await expect(h.page.locator("#step")).toHaveText("done");
}, 60_000);

test("a reload of a followed job's address re-attaches to the job this browser kept, so its finish is handled here", async () => {
  await h.page.evaluate(() => localStorage.setItem("console.import.applyJob", JSON.stringify({ runId: "run-2", digest: "d" })));
  // A hash change alone keeps the document: each address is loaded afresh, as a reload does.
  const load = async (hash: string) => (await h.page.goto(`${h.url}${hash}`), await h.page.reload(), h.page.locator("#step"));
  await expect(await load("#/people/import?mode=sheet&run=run-2")).toHaveText("job");
  // Another run in the address is that run's result, whatever this browser kept.
  await expect(await load("#/people/import?run=run-3")).toHaveText("done");
}, 60_000);

test("a check stands only under the reading it was made for, whatever it was asked by", async () => {
  type Harness = { left: Harness["ws"]; ws: { startPreview: (p: object, s: object) => void; setDry: (d: object) => void; restart: () => void; toSheets: () => void; signal: AbortSignal } };
  const step = h.page.locator("#step");
  const act = (what: "read" | "check" | "restart", run_id = "") => h.page.evaluate(([to, run]) => {
    const { ws } = window as unknown as Harness;
    if (to === "read") ws.startPreview({ run_id: run }, { file: new File([], "staff.xlsx"), start: "", end: "" });
    else if (to === "check") ws.setDry({ run_id: run });
    else ws.restart();
  }, [what, run_id]);
  await h.page.evaluate(() => localStorage.clear());
  await h.page.goto(`${h.url}#/people/import`);
  await h.page.reload();
  await expect(step).toHaveText("upload");
  await act("read", "run-1");
  await act("check", "run-1");
  await expect(step).toHaveText("dryrun");
  await act("restart");
  await expect(step).toHaveText("upload");
  // A corrected cell of the first file answers with a new check of it, too late.
  await act("check", "run-1");
  await expect(step).toHaveText("upload");
  await act("read", "run-2");
  await expect(step).toHaveText("preview");
  await h.page.evaluate(() => { const page = window as unknown as Harness; page.left = page.ws; });
  await act("restart");
  await act("read", "run-3");
  await act("check", "run-3");
  await expect(step).toHaveText("dryrun");
  // One that was asked by the page of the file before does not take the place of this file's check either.
  await h.page.evaluate(() => (window as unknown as Harness).left.setDry({ run_id: "run-2" }));
  await expect(step).toHaveText("dryrun");
  // Back to the columns: a check that still runs ends there too, so it does not bring the user forward again.
  expect(await h.page.evaluate(() => {
    const { signal, toSheets } = (window as unknown as Harness).ws;
    return [signal.aborted, (toSheets(), signal.aborted)];
  })).toEqual([false, true]);
  await expect(step).toHaveText("preview");
}, 60_000);

// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { chromium, openBrowserTestPage, type Browser, type Page } from "../../../lib/browser-test";
import { pickerTestServer } from "../../../ui/server-picker/browser-test";
import { commitLabel } from "../../../ui/composer/actions";

const PERSON = "00000000-0000-4000-8000-000000000001";
const ENTRY = "00000000-0000-4000-8000-0000000000e1";
let server: Awaited<ReturnType<typeof pickerTestServer>>;
let browser: Browser;
let page: Page;
let url: string;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await pickerTestServer("attendance-declared-approval", `
    import { createElement as h } from 'react';
    import { createRoot } from 'react-dom/client';
    import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
    import { loadCatalog } from '@console/i18n';
    import { DeclaredOvertimeApproval } from '/apps/web/src/features/attendance/ui/declared-overtime-approval.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('ko');
    createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() },
      h('output', { id: 'ready' }, 'ready'),
      h(DeclaredOvertimeApproval, { employee: '${PERSON}', date: '2026-10-06', entryId: '${ENTRY}', open: 120 })));
  `);
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
  url = `http://localhost:${(server.httpServer!.address() as { port: number }).port}/attendance-declared-approval`;
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

async function serve(level: "approve") {
  const sent: { path: string; body: unknown }[] = [];
  await page.unrouteAll({ behavior: "ignoreErrors" });
  await page.route("**/api/v1/**", (route) => route.fulfill({ status: 404, json: { code: "not_found" } }));
  await page.route("**/api/v1/access/me", (route) => route.fulfill({ json: { is_ops: false, entries: [{ grant_id: "grant", domain: "attendance", level, enforcement: "ENFORCED", scope: { kind: "TENANT" } }] } }));
  await page.route("**/api/v1/attendance/people/*/declared-overtime-decisions", (route) => {
    sent.push({ path: new URL(route.request().url()).pathname, body: route.request().postDataJSON() });
    return route.fulfill({ status: 201, json: { id: "decision" } });
  });
  return sent;
}

const approve = () => page.getByRole("button", { name: t("attendance.overtime.declared.approve") });

test("an approver approves the day's open typed overtime for its entry with a reason", async () => {
  const sent = await serve("approve");
  await openBrowserTestPage(page, url, page.locator("#ready"));
  await approve().click();
  await page.getByRole("textbox", { name: new RegExp(`^${t("attendance.overtime.decision.reason")}`) }).fill("Stayed for the year-end count");
  await page.getByRole("button", { name: commitLabel({ kind: "attendanceOvertimeDecision", mode: "record" }), exact: true }).click();
  await expect.poll(() => sent).toEqual([{ path: `/api/v1/attendance/people/${PERSON}/declared-overtime-decisions`, body: {
    work_date: "2026-10-06", entry_id: ENTRY, reason: "Stayed for the year-end count",
  } }]);
});

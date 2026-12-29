// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect } from "@playwright/test";
import { afterAll, beforeAll, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { chromium, dropRoutes, openBrowserTestPage, type Browser, type Page } from "../../../lib/browser-test";
import { pickerTestServer } from "../../../ui/server-picker/browser-test";
import { dateText } from "../present";

const [CREW, FIRST, SECOND, OTHER] = [1, 2, 3, 4].map((n) => `00000000-0000-4000-8000-00000000000${n}`);
const people = [
  { id: FIRST, name: "Minseok Kim", employee_number: "10022" },
  { id: SECOND, name: "Minseok Kim", employee_number: "10047" },
  { id: OTHER, name: "Hajun Yun", employee_number: "10001" },
];
let server: Awaited<ReturnType<typeof pickerTestServer>>;
let browser: Browser;
let page: Page;
let url: string;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await pickerTestServer("attendance-crew-members-namesake", `
    import { createElement as h } from 'react';
    import { createRoot } from 'react-dom/client';
    import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
    import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router';
    import { loadCatalog } from '@console/i18n';
    import { CrewMembersSheet } from '/apps/web/src/features/attendance/ui/crew-members-sheet.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('ko');
    const saved = () => { document.getElementById('done').textContent = 'saved'; };
    const crew = { id: '${CREW}', name: 'Crew A' };
    const root = createRootRoute({ component: () => h('main', null, h(CrewMembersSheet, { crew, onClose: () => {}, onPlaced: saved }), h('output', { id: 'done' })) });
    const router = createRouter({ routeTree: root, history: createMemoryHistory() });
    createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() }, h(RouterProvider, { router })));
  `);
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
  url = `http://localhost:${(server.httpServer!.address() as { port: number }).port}/attendance-crew-members-namesake`;
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

test("a person who shares a name stays in the list until the digits are given or the person is taken out, and nothing is saved before", async () => {
  const sent: { employee_ids: string[] }[] = [];
  await dropRoutes(page);
  await page.route("**/api/v1/**", (route) => route.fulfill({ status: 404, json: { code: "not_found" } }));
  await page.route("**/api/v1/employees?**", (route) => {
    const q = new URL(route.request().url()).searchParams.get("search") ?? "";
    const items = people.filter((p) => p.name.includes(q));
    return route.fulfill({ json: { items, total: items.length } });
  });
  await page.route("**/members", (route) => { sent.push(route.request().postDataJSON()); return route.fulfill({ json: { id: CREW, members: [] } }); });
  await openBrowserTestPage(page, url, page.getByRole("dialog"));

  const search = page.getByRole("combobox", { name: t("attendanceCrews.crews.people") });
  const list = page.getByRole("list", { name: t("attendanceCrews.crews.chosen") }).getByRole("listitem");
  const digits = page.getByRole("textbox", { name: t("uiServerPicker.homonym", { count: 2, digits: 4 }) });
  const pick = async (name: string, number: string) => {
    await search.fill(name);
    await page.getByRole("option", { name: number }).click();
  };
  await pick("Minseok", "10022");
  await pick("Minseok", "10047");
  await pick("Hajun", "Hajun");
  await expect(list).toHaveCount(3);
  await expect(digits).toHaveCount(2);

  await page.getByLabel(t("attendanceCrews.crews.from")).first().fill("2099-10-12");
  const save = page.getByRole("button", { name: t("attendanceCrews.crews.placeCommit", { count: 3, date: dateText("2099-10-12") }) });
  await expect(save).toBeDisabled();
  await expect(save).toHaveAccessibleDescription(new RegExp(t("attendanceCrews.crews.homonym", { name: "Minseok Kim", digits: 4 })));

  // The answer keeps the person and gives the cursor back to the search.
  await digits.first().fill("0022");
  await expect(digits).toHaveCount(1);
  await expect(search).toBeFocused();
  await page.getByRole("button", { name: /10047/ }).click();
  await expect(list).toHaveCount(2);
  await page.getByRole("button", { name: t("attendanceCrews.crews.placeCommit", { count: 2, date: dateText("2099-10-12") }) }).click();
  await expect(page.locator("#done")).toHaveText("saved");
  expect(sent.map((b) => b.employee_ids)).toEqual([[FIRST, OTHER]]);
}, 60_000);

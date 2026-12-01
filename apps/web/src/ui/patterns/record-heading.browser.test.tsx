// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule } from "../../lib/gallery-browser-test";

let app: Awaited<ReturnType<typeof mountBrowserModule>>;
beforeAll(async () => {
  app = await mountBrowserModule({
    slug: "record-heading-revocation", lang: "en", readySelector: "html",
    viewport: { width: 390, height: 844 },
    moduleCode: `
      import React, { useState } from "react";
      import { createRoot } from "react-dom/client";
      import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
      import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from "@tanstack/react-router";
      import { ApiError } from "@console/api";
      import { loadCatalog } from "@console/i18n";
      import { get } from "/apps/web/src/lib/query.ts";
      import { useLabeledWorkspaceTabs, useResolvedTabTitle } from "/apps/web/src/shell/console/tab-titles.ts";
      import { useRoutePresentation } from "/apps/web/src/lib/react/announce.ts";
      import { readGroup } from "/apps/web/src/lib/react/query-view.ts";
      import { RegisterTotals } from "/apps/web/src/ui/patterns/register-totals.tsx";
      await loadCatalog("en");
      const h = React.createElement;
      const client = new QueryClient({defaultOptions:{queries:{retry:false}}});
      const path = "/people/emp-1";
      const tabs = [{ href: path, label: "Old private label" }];
      const employee = get("/api/v1/employees/{id}", { params: { path: { id: "emp-1" } } });
      function changeTab(status) {
        void client.fetchQuery({...employee, staleTime:0, queryFn:async () => {
          if(status !== 200) throw new ApiError(status, "forbidden", "");
          return {employee:{name:"Private employee",employee_number:"123"}};
        }}).catch(() => {});
      }
      function TabNames() {
        const selected = useResolvedTabTitle({pathname:path,allLinks:[],platform:false});
        const open = useLabeledWorkspaceTabs(tabs);
        return h("aside", null,
          ...[200,403,404].map(status => h("button",{key:status,onClick:()=>changeTab(status)},"Read "+status)),
          h("output",{id:"selected-tab"},selected.title),h("output",{id:"background-tab"},open[0].label));
      }
      function Screen() {
        useRoutePresentation("/", true);
        const [phase, setPhase] = useState("ready");
        const record = { isPending: false, error: null, data: { name: "Confidential name" }, refetch() {} };
        const detail = { ...record, isPlaceholderData: phase === "placeholder",
          error: ["403","404"].includes(phase) ? new ApiError(Number(phase), "forbidden", "") : null };
        return h(React.Fragment, null, h(TabNames),
          ...["ready","403","404","placeholder"].map(value => h("button", { key: value, onClick: () => setPhase(value) }, value)),
          h(RegisterTotals, { q: readGroup([record, detail]),
            head: { title: "Voucher", titleId: "private-record-heading", recordTitle: record.data.name,
              // A fact that reveals itself late, as a pending count does.
              meta: h(React.Fragment, null, "Private branch", h("i", { style: { visibility: "visible" } }, "Late fact")) },
            back: { to: "/", label: "Return to register" }, register: h("div", null, "Voucher lines") }));
      }
      const router = createRouter({routeTree:createRootRoute({component:Screen}),history:createMemoryHistory({initialEntries:["/"]})});
      await router.load();
      createRoot(document.getElementById("root")).render(h(QueryClientProvider,{client},h(RouterProvider,{router})));
    `,
  });
}, 60_000);
afterAll(async () => { await app?.close(); }, 60_000);

test("a background refusal hides the record heading and metadata through placeholder recovery", async () => {
  const { page } = app;
  page.setDefaultTimeout(8_000);
  const heading = page.getByRole("heading", { level: 1 });
  for (const status of ["403", "404"]) {
    expect(await heading.textContent()).toBe("Confidential name");
    await page.getByRole("button", { name: status, exact: true }).click();
    await page.getByRole("link", { name: "Return to register" }).waitFor();
    expect(await heading.textContent()).toBe("Voucher");
    await page.waitForFunction(() => document.title.includes("Voucher") && !document.title.includes("Confidential name"));
    expect(await page.getByText("Private branch").count()).toBe(0);
    await page.getByRole("button", { name: "placeholder" }).click();
    expect(await heading.textContent()).toBe("Voucher");
    await page.getByRole("button", { name: "ready" }).click();
    await page.getByText("Private branch").waitFor();
    await page.waitForFunction(() => document.title.includes("Confidential name"));
    expect(await heading.textContent()).toBe("Confidential name");
  }
}, 30_000);

test("a placeholder read keeps the record's facts in their place but never shows them", async () => {
  const { page } = app;
  page.setDefaultTimeout(8_000);
  // How the browser paints each text: Playwright counts text inside a `display: contents` box as visible whatever its style.
  const painted = () => page.evaluate(() => {
    const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    const seen: string[] = [];
    for (let n = walk.nextNode(); n; n = walk.nextNode()) {
      if (/Private branch|Late fact/.test(n.textContent ?? "")) seen.push(`${n.textContent}: ${getComputedStyle(n.parentElement!).visibility}`);
    }
    return seen;
  });
  await page.setViewportSize({ width: 1440, height: 900 });
  try {
    await page.getByRole("button", { name: "ready", exact: true }).click();
    await page.getByText("Late fact").waitFor();
    expect(await painted()).toEqual(["Private branch: visible", "Late fact: visible"]);
    await page.getByRole("button", { name: "placeholder", exact: true }).click();
    // The facts belong to the last key: they hold their room for the controls beside them, unseen, late parts included.
    await expect.poll(painted).toEqual(["Private branch: hidden", "Late fact: hidden"]);
    await page.getByRole("button", { name: "ready", exact: true }).click();
    await expect.poll(painted).toEqual(["Private branch: visible", "Late fact: visible"]);
  } finally {
    await page.setViewportSize({ width: 390, height: 844 });
  }
}, 30_000);

test("mounted workspace tabs react to cache refusal and recovery without another navigation", async () => {
  const { page } = app;
  const labels = page.locator("#selected-tab, #background-tab");
  await labels.first().waitFor();
  const fallback = await labels.allTextContents();
  expect(fallback).toHaveLength(2);
  expect(fallback.join(" ")).not.toContain("Old private label");
  for (const status of [403, 404]) {
    await page.getByRole("button", { name: "Read 200" }).click();
    await expect.poll(() => labels.allTextContents()).toEqual([
      expect.stringContaining("Private employee"), expect.stringContaining("Private employee"),
    ]);
    await page.getByRole("button", { name: "Read " + status }).click();
    await expect.poll(() => labels.allTextContents()).toEqual(fallback);
  }
}, 30_000);

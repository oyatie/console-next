// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { createHash } from "node:crypto";
import { resolve } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { createServer, type ViteDevServer } from "vite";
import { browserTestOptimizeDeps, chromium, type Browser, type Page } from "../../../lib/browser-test";
let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false,
    cacheDir: ".cache/payroll-validation-browser",
    logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    resolve: { dedupe: ["react", "react-dom"] },
    server: {
      host: "127.0.0.1",
      port: 0,
      hmr: false,
      watch: null,
      fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] },
    },
    plugins: [
      {
        name: "payroll-validation-browser",
        resolveId: (id) => (id === "/review-test.js" ? "\0review-test" : undefined),
        load: (id) =>
          id === "\0review-test"
            ? `
        import {createElement as h} from 'react';import {createRoot} from 'react-dom/client';
        import {QueryClient,QueryClientProvider} from '@tanstack/react-query';
        import {createRootRoute,createRouter,createMemoryHistory,RouterProvider} from '@tanstack/react-router';
        import {loadCatalog} from '@console/i18n';
        import {ProfessionalValidationSheet} from '/apps/web/src/features/payroll/ui/professional-validation-sheet.tsx';
        await loadCatalog('ko');
        const root=createRootRoute({component:()=>h(ProfessionalValidationSheet,{run:'00000000-0000-4000-8000-000000000001',onClose:()=>{}})});
        const router=createRouter({routeTree:root,history:createMemoryHistory({initialEntries:['/']})});
        createRoot(document.getElementById('root')).render(h(QueryClientProvider,{client:new QueryClient({defaultOptions:{queries:{retry:false}}})},h(RouterProvider,{router})));
      `
            : undefined,
        configureServer(s) {
          s.middlewares.use((req, res, next) => {
            if (req.url !== "/review-test") return next();
            res.setHeader("content-type", "text/html");
            res.end(
              '<html><body><div id="root"></div><script type="module" src="/review-test.js"></script></body></html>',
            );
          });
        },
      },
    ],
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage();
  page.setDefaultTimeout(3000);
  page.setDefaultNavigationTimeout(5000);
  await loadCatalog("ko");
}, 60000);
afterAll(async () => {
  await browser?.close();
  await server?.close();
});
test("an independent reviewer compares the document bytes before approving the professional case record", async () => {
  const bytes = Buffer.from("Signed test document");
  const hash = createHash("sha256").update(bytes).digest("hex");
  const proposal = "00000000-0000-4000-8000-000000000002";
  const recorded: unknown[] = [];
  await page.route("**/api/v1/payroll/runs/*/professional-validation", async (route) => {
    if (route.request().method() === "POST") {
      recorded.push(route.request().postDataJSON());
      return route.fulfill({ json: proposal });
    }
    return route.fulfill({
      json: {
        pay_date: "2026-06-30",
        calculation_version: 1,
        rate_table_version: "reviewed",
        legacy_record: false,
        latest: {
          id: proposal,
          revision: 1,
          action: "PROPOSE",
          evidence_code: "EV-REVIEW",
          can_review: true,
          gate: { professional_validation: { artifact_sha256: hash } },
        },
      },
    });
  });
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.goto(`${server.resolvedUrls!.local[0]}review-test`);
  await expect
    .poll(async () => (errors.length ? errors.join(",") : await page.locator('input[type="file"]').count()), {
      timeout: 6000,
    })
    .toBe(1);
  const file = page.getByLabel(t("payrollReview.file"));
  await file.setInputFiles({ name: "wrong.pdf", mimeType: "application/pdf", buffer: Buffer.from("Different bytes") });
  await page.getByText(t("payrollReview.digestMismatch")).waitFor();
  await file.setInputFiles({ name: "review.pdf", mimeType: "application/pdf", buffer: bytes });
  await page.getByText(t("payrollReview.attest"), { exact: true }).click();
  await page.locator('button[type="submit"]').click();
  await expect.poll(() => recorded.length).toBe(1);
  expect(recorded[0]).toEqual({
    action: "APPROVE",
    proposal_id: proposal,
    matches_professional_record: true,
    observed_sha256: hash,
  });
});

test("a malformed professional record identifies the field and cannot be proposed", async () => {
  await page.route("**/api/v1/payroll/runs/*/professional-validation", route => route.fulfill({json:{
    pay_date: "2026-11-25", rate_table_version: "reviewed", legacy_record: false, latest: null,
  }}));
  await page.goto(`${server.resolvedUrls!.local[0]}review-test`);
  const input = page.getByLabel(t("payrollReview.record"));
  for (const invalid of ["{", JSON.stringify({professional_validation:null,golden_cases:[{}]})]) {
    await input.fill(invalid);
    await page.getByText(t("payrollReview.invalidRecord"), { exact: true }).waitFor();
    expect(await input.getAttribute("aria-invalid")).toBe("true");
    expect(await page.locator('button[type="submit"]').count()).toBe(0);
  }
});

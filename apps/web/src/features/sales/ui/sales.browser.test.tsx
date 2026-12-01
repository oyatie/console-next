// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { browserTestOptimizeDeps, chromium, type Browser, type Page } from "../../../lib/browser-test";

const [fixture] = Object.values(
  import.meta.glob<string>("./sales.browser-fixture.tsx", { query: "?url", import: "default", eager: true }),
);
let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  server = await createServer({
    configFile: false,
    cacheDir: ".cache/internal-sales-test",
    logLevel: "error",
    optimizeDeps: {
      ...browserTestOptimizeDeps,
      entries: ["apps/web/src/features/sales/ui/sales.browser-fixture.tsx"],
    },
    define: { "process.env.VIRT_ON": "true" },
    server: {
      host: "127.0.0.1",
      port: 0,
      watch: null,
      hmr: false,
      fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] },
    },
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await page.route(/\/sales\/(listings|inquiries)(?:\?.*)?$/, (route) =>
    route.request().resourceType() === "document"
      ? route.fulfill({
          contentType: "text/html",
          body: `<html lang="en"><title>Sales</title><div id="root"></div><script type="module" src="${fixture}"></script></html>`,
        })
      : route.fallback(),
  );
}, 60_000);
afterAll(async () => {
  await browser?.close();
  await server?.close();
});

test.each(["baseline", "console"])(
  "a listing is created, amended and withdrawn in %s",
  async (view) => {
    const ops: { method: string; body: Record<string, unknown> | null; key: string | null }[] = [];
    let listing: Record<string, unknown> | undefined;
    await page.route("**/api/v1/sales/listings**", async (route) => {
      const req = route.request(),
        method = req.method();
      if (method === "GET")
        return route.fulfill({ json: { items: listing ? [listing] : [], total: listing ? 1 : 0 } });
      const body = req.postDataJSON();
      ops.push({ method, body, key: await req.headerValue("idempotency-key") });
      if (method === "POST") {
        listing = {
          ...body,
          id: "00000000-0000-4000-8000-000000000001",
          created_at: "2026-01-12T02:00:00Z",
          updated_at: "2026-01-12T02:00:00Z",
          media: [],
        };
        return route.fulfill({ status: 201, json: { id: listing!.id } });
      }
      listing = { ...listing, ...(method === "DELETE" ? { status: "WITHDRAWN" } : body) };
      return route.fulfill({ status: 204 });
    });
    await page.goto(`${server.resolvedUrls!.local[0]}sales/listings?view=${view}`);
    await page.getByRole("button", { name: "Create listing" }).click();
    await page.getByRole("textbox", { name: /^Model/ }).fill("FD 30");
    await page.locator('button[type="submit"]').click();
    await page.getByText("FD 30", { exact: true }).first().click();
    await page.getByRole("button", { name: "Edit listing" }).click();
    await page.getByLabel(/^Location/).fill("Depot");
    await page.locator('button[type="submit"]').click();
    await element(page.getByText("Depot", { exact: true })).toBeVisible();
    await page.getByRole("button", { name: "Withdraw listing" }).click();
    await page.locator('button[type="submit"]').click();
    await element(page.getByText("Withdrawn", { exact: true }).first()).toBeVisible();
    expect(ops.map((o) => o.method)).toEqual(["POST", "PATCH", "DELETE"]);
    expect(ops[0]?.body).toMatchObject({ status: "DRAFT", model_name: "FD 30" });
    expect(ops[1]?.body).toEqual({ location: "Depot" });
    expect(ops.every((o) => Boolean(o.key))).toBe(true);
  },
  45_000,
);

test.each(["baseline", "console"])(
  "an operator can review contact details and triage an inquiry in %s",
  async (view) => {
    const lead = {
      id: "00000000-0000-4000-8000-000000000002",
      name: "Buyer",
      phone: "01011112222",
      topic: "RENTAL",
      status: "NEW",
      created_at: "2026-01-12T02:00:00Z",
      updated_at: "2026-01-12T02:00:00Z",
      message: "Rental request",
    };
    let key: string | null = null;
    await page.route("**/api/v1/sales/inquiries**", async (route) => {
      if (route.request().method() === "PATCH") {
        lead.status = route.request().postDataJSON().status;
        key = await route.request().headerValue("idempotency-key");
        return route.fulfill({ status: 204 });
      }
      return route.fulfill({ json: { total: 1, items: [lead] } });
    });
    await page.goto(`${server.resolvedUrls!.local[0]}sales/inquiries?view=${view}`);
    await page.getByText("Buyer", { exact: true }).first().click();
    await element(page.getByText(lead.phone)).toBeVisible();
    await page.getByRole("button", { name: "Mark as contacted" }).click();
    await element(page.getByText("Inquiry status changed to Contacted")).toBeVisible();
    expect(lead.status).toBe("CONTACTED");
    expect(key).toBeTruthy();
  },
  45_000,
);

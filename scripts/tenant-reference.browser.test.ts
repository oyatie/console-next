// SPDX-License-Identifier: LicenseRef-Proprietary
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, beforeAll, test } from "vitest";
import { expect, type Browser, type Page } from "@playwright/test";
import { browserEngine } from "../apps/web/src/lib/browser-test";
import { build } from "./tenant-reference/build.mjs";
import { guides } from "./tenant-reference/guides.mjs";

let browser: Browser;
let page: Page;
let out: string;

beforeAll(async () => {
  out = mkdtempSync(join(tmpdir(), "operator-guide-"));
  build(out);
  browser = await browserEngine().launch();
  page = await browser.newPage({ viewport: { width: 390, height: 844 } });
}, 60_000);

afterAll(async () => {
  try {
    await browser?.close();
  } finally {
    if (out) rmSync(out, { recursive: true, force: true });
  }
});

test("published help and API previews work with keyboard, narrow layouts and no external requests", async () => {
  const unexpected: string[] = [];
  await page.route("**/*", route => {
    const { hostname, pathname } = new URL(route.request().url());
    const site = hostname === "docs.example.test" ? "docs" : hostname === "api.example.test" ? "api" : undefined;
    const file = pathname === "/" ? "index.html" : pathname.slice(1);
    if (!site || !["index.html", "en.html", "style.css", "search.js", "openapi.json"].includes(file)) {
      unexpected.push(route.request().url());
      return route.abort();
    }
    const contentType = file.endsWith(".html") ? "text/html" : file === "style.css" ? "text/css" :
      file === "search.js" ? "text/javascript" : "application/json";
    return route.fulfill({ contentType: contentType + "; charset=utf-8", body: readFileSync(join(out, site, file)) });
  });
  const title = guides.find(([key]) => key === "department-attendance")[2][0];
  for (const [path, word, id] of [
    ["docs.example.test/", title.normalize("NFD"), "department-attendance"],
    ["docs.example.test/en.html", "SUBTOTAL", "department-register"],
    ["docs.example.test/", guides.find(([key]) => key === "annual-withholding")[2][0], "annual-withholding"],
    ["docs.example.test/en.html", "yearly withholding", "annual-withholding"],
    ["docs.example.test/", guides.find(([key]) => key === "itemized-earnings")[2][0], "itemized-earnings"],
    ["docs.example.test/en.html", "expected_net_won", "itemized-earnings"],
    ["api.example.test/", "unresolved_count", "reviewMyAnnualWithholding"],
    ["api.example.test/", "scope_limited", "getPayrollRun"],
  ]) {
    await page.goto("https://" + path);
    const input = page.getByRole("searchbox");
    await input.fill("no-match-913");
    await expect(page.getByRole("status")).toBeVisible();
    await input.fill(word);
    await expect(page.getByRole("status")).toBeHidden();
    const link = page.locator('aside a[href="#' + id + '"]');
    await expect(link).toBeVisible();
    await link.focus();
    await page.keyboard.press("Enter");
    await expect(page.locator("section:target")).toHaveAttribute("id", id);
    for (const width of [390, 1280, 1440]) {
      await page.setViewportSize({ width, height: 844 });
      await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    }
    await page.setViewportSize({ width: 390, height: 844 });
  }
  const run = page.locator("#getPayrollRun");
  await run.locator("summary").first().click();
  await expect(run.getByText("path · required", { exact: true })).toBeVisible();
  await page.goto("https://docs.example.test/");
  await page.getByRole("searchbox").fill("observer");
  await page.locator('aside a[href="#policy-review"]').click();
  const language = page.locator("header a[lang]");
  await expect(language).toHaveAttribute("href", "en.html#policy-review");
  await language.click();
  await expect(page).toHaveURL("https://docs.example.test/en.html#policy-review");
  const selected = page.locator("section:target");
  await expect(selected.locator("ol li")).toHaveCount(4);
  await expect(selected.locator("ol li").nth(2)).toContainText("observer");
  await expect(selected).toContainText("Approval leaves live access unchanged");
  await expect(language).toHaveAttribute("href", "index.html#policy-review");
  await page.getByRole("searchbox").fill("no-match-913");
  await expect(language).toHaveAttribute("href", "index.html");
  expect(unexpected).toEqual([]);
}, 60_000);

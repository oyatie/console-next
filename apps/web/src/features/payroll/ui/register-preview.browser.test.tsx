// SPDX-License-Identifier: LicenseRef-Proprietary
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { i18n, loadCatalog, t } from "@console/i18n";
import { browserEngine, openBrowserTestPage, startHarness } from "../../../lib/browser-test";
import { sourceHeaders } from "../domain/wage-source-sheet";

const application = `
import { createElement as h, useState } from "react";
import { createRoot } from "react-dom/client";
import { i18n, loadCatalog } from "@console/i18n";
import { RunWageSources } from "/apps/web/src/features/payroll/ui/run-wage-sources.tsx";
import "/apps/web/src/app.css";
i18n.set(location.search.includes("en") ? "en" : "ko");
await loadCatalog();
function Upload() {
  const [selection, onChange] = useState({});
  return h(RunWageSources, { lines: [], selection, onChange });
}
createRoot(document.getElementById("root")).render(h(Upload));
`;
let harness: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  harness = await startHarness("payroll-register-preview", application);
  harness.page.setDefaultTimeout(10_000);
}, 60_000);
afterAll(async () => { await harness?.close(); });

function file(incomeTax: string) {
  const row: Record<string, string> = {
    employee_id: "00000000-0000-4000-8000-000000000010", expected_revision: "0", source_ref: "private-record",
    monthly_gross_pay_won: "3100000", table_version: "fixture", monthly_income_tax_won: "500", local_income_tax_won: "50",
    expected_gross_won: "3100000", expected_deductions_won: "1400", expected_net_won: "3098600",
    expected_national_pension_won: "1000", expected_health_insurance_won: "0", expected_long_term_care_won: "0",
    expected_employment_insurance_won: "0", expected_income_tax_won: incomeTax, expected_local_income_tax_won: "50",
    expected_provisional_settlement_won: "-150", expected_other_deductions_won: "0",
  };
  return csv(row);
}

function csv(row: Record<string, string>) {
  const data = [sourceHeaders.join(","), sourceHeaders.map(key => row[key] ?? "").join(",")].join("\n");
  return { name: "review.csv", mimeType: "text/csv", buffer: Buffer.from(data) };
}

test.each(["ko", "en"] as const)("selecting a replacement file removes the earlier register totals in %s", async locale => {
  await loadCatalog(locale);
  i18n.set(locale);
  const { page, url } = harness;
  const calls: string[] = [];
  const api = (value: URL) => value.pathname.startsWith("/api/");
  await page.route(api, route => { calls.push(route.request().method()); return route.abort(); });
  try {
    await page.setViewportSize({ width: 390, height: 844 });
    const input = page.locator('input[type="file"]');
    await openBrowserTestPage(page, url + "?" + locale, input);
    await input.setInputFiles(file("500"));
    const total = page.getByText("3,098,600", { exact: true });
    await expect(total).toBeVisible();
    const held = new RegExp(t("payrollRun.source.read", { name: "review.csv", time: "TIME" }).replace("TIME", ".*\\d:\\d\\d:\\d\\d.*"));
    await expect(page.getByText(held)).toBeVisible();
    const split = page.getByText(t("payrollRun.source.splitTotals"), { exact: true });
    await expect(split).toBeVisible();
    await split.press("Enter");
    await expect(page.getByText("-150", { exact: true })).toBeVisible();
    for (const width of [390, 1280, 1440]) {
      await page.setViewportSize({ width, height: 844 });
      for (const theme of ["light", "dark"]) {
        await page.evaluate(value => { document.documentElement.dataset.theme = value; }, theme);
        await expect(total).toBeVisible();
        expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
        if (width === 390) expect((await split.boundingBox())?.height).toBeGreaterThanOrEqual(44);
      }
    }
    await input.setInputFiles(file("501"));
    await expect(page.getByText(t("payrollRun.source.rowError", { row: 2 }))).toBeVisible();
    await expect(total).toHaveCount(0);
    await expect(split).toHaveCount(0);
    await expect(page.getByText("-150", { exact: true })).toHaveCount(0);
    await input.setInputFiles(file("500"));
    await expect(total).toBeVisible();
    await input.setInputFiles([]);
    await expect(total).toHaveCount(0);
    await expect(page.getByText(held)).toHaveCount(0);
    expect(calls).toEqual([]);
  } finally {
    await page.unroute(api);
    i18n.set("ko");
  }
}, 60_000);

test("a file corrected on disk under its own name is read again when it is chosen again", async () => {
  await loadCatalog("ko");
  const { page, url } = harness;
  const folder = mkdtempSync(join(tmpdir(), "wage-file-"));
  const path = join(folder, "wages.csv");
  const save = (gross: string, net: string) => writeFileSync(path, csv({
    employee_id: "00000000-0000-4000-8000-000000000010", expected_revision: "0", source_ref: "private-record", monthly_gross_pay_won: gross,
    table_version: "fixture", monthly_income_tax_won: "500", local_income_tax_won: "50", expected_gross_won: gross, expected_deductions_won: "550", expected_net_won: net,
  }).buffer);
  const input = page.locator('input[type="file"]');
  const pick = async () => {
    const picker = page.waitForEvent("filechooser");
    await input.click();
    return picker;
  };
  const reads = async (net: string) => {
    await expect(page.getByText(net, { exact: true })).toBeVisible();
    await expect(page.getByText(t("payrollRun.source.fileTotals"), { exact: true })).toHaveCount(1);
  };
  try {
    await openBrowserTestPage(page, url, input);
    save("3100000", "3099450");
    await (await pick()).setFiles(path);
    await reads("3,099,450");
    save("3200000", "3199450");
    await (await pick()).setFiles(path);
    await reads("3,199,450");
    // A picker closed without a choice keeps the file that is held, and the page still names it.
    await pick();
    await reads("3,199,450");
    await expect(page.getByText(/^wages\.csv/)).toBeVisible();
    if (browserEngine().name() !== "chromium") return;
    save("3300000", "3299450");
    const box = (await input.boundingBox())!;
    const devtools = await page.context().newCDPSession(page);
    for (const net of ["3,299,450", "3,399,450"]) {
      for (const type of ["dragEnter", "dragOver", "drop"] as const)
        await devtools.send("Input.dispatchDragEvent", { type, x: box.x + 20, y: box.y + box.height / 2, data: { items: [], files: [path], dragOperationsMask: 1 } });
      await reads(net);
      save("3400000", "3399450");
    }
  } finally {
    rmSync(folder, { recursive: true });
  }
}, 60_000);

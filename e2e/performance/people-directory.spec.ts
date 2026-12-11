// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { COMPANY, importPeople } from "../people-directory.fixture";
import { tenantWithExecutive } from "../setup-flows";

// A trace snapshots the page on its main thread at every step, which these timed paints would pay for.
test.use({ trace: "off" });

test("served directory paints its first rows within 2 seconds of the navigation response", { tag: ["@hr", "@performance"] }, async ({ browser }, info) => {
  test.skip(process.env.E2E_SERVED !== "1", "Performance tier requires the served CONSOLE_WEB_DIST build");
  test.setTimeout(600_000);
  const { admin } = await tenantWithExecutive(browser, "directoryperf", COMPANY);
  await importPeople(admin);
  await admin.setViewportSize({ width: 1440, height: 900 });
  await admin.addInitScript(() => {
    // The first data row has a name and a number header cell, in an order each style sets; find the number by its text.
    const firstRow = () => [...document.querySelectorAll('[role="grid"][aria-label="직원"] [aria-rowindex="2"] [role="rowheader"]')].find(cell => cell.textContent?.trim() === "D-0001");
    const observer = new MutationObserver(() => {
      if (!firstRow()) return;
      observer.disconnect();
      requestAnimationFrame(function markVisibleRow() {
        const row = firstRow();
        if (row && !row.closest('[inert],[aria-hidden="true"]') && row.checkVisibility({ visibilityProperty: true })) {
          const box = row.getBoundingClientRect();
          if (box.width > 0 && box.height > 0 && box.top < innerHeight && box.bottom > 0 && box.left < innerWidth && box.right > 0) {
            performance.mark("directory:first-rows");
            return;
          }
        }
        requestAnimationFrame(markVisibleRow);
      });
    });
    observer.observe(document, { subtree: true, childList: true });
  });
  for (let run = 1; run <= 3; run++) {
    await admin.goto("/people");
    await expect(admin.getByRole("grid", { name: "직원", exact: true }).getByRole("rowheader", { name: "D-0001", exact: true })).toBeVisible();
    // The row is already visible here, so a missing mark means the marker no longer matches the page.
    await admin.waitForFunction(() => performance.getEntriesByName("directory:first-rows").length > 0, undefined, { timeout: 10_000 });
    const timing = await admin.evaluate(() => {
      const navigation = performance.getEntriesByType("navigation")[0] as PerformanceNavigationTiming;
      const [paint] = performance.getEntriesByName("directory:first-rows", "mark");
      return { responseStart: navigation.responseStart, firstRows: paint!.startTime - navigation.responseStart };
    });
    await info.attach(`response-to-first-rows-${run}`, { body: JSON.stringify(timing), contentType: "application/json" });
    console.log(`directory first rows ${run}: ${timing.firstRows.toFixed(1)} ms from navigation response`);
    expect(timing.firstRows).toBeGreaterThan(0);
    expect(timing.firstRows).toBeLessThanOrEqual(2000);
  }
  await admin.context().close();
});

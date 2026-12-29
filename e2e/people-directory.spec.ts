// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { expectAccessible, fits } from "./a11y";
import { gotoAndWait, reloadAndWait } from "./flows";
import { tenantWithExecutive } from "./setup-flows";
import { COMPANY, importPeople } from "./people-directory.fixture";
import { forgetResize } from "./stability";
import { openPaneRecord } from "./helpers/roster";
import { loadCatalog, t } from "@console/i18n";
import { ko } from "../packages/i18n/src/catalogs/ko";

test.beforeAll(() => loadCatalog("ko"));

test("directory headers sort server pages, survive reload, and fit the roster and personnel card", { tag: "@hr" }, async ({ browser }, info) => {
  test.setTimeout(600_000);
  const { admin } = await tenantWithExecutive(browser, "directorysort", COMPANY);
  await importPeople(admin);
  await admin.setViewportSize({ width: 1440, height: 900 });
  await forgetResize(admin);
  await gotoAndWait(admin, "/people");
  const grid = admin.getByRole("grid", { name: "직원" });
  await expect(grid.getByRole("rowheader", { name: "D-0001", exact: true })).toBeVisible();
  expect(await grid.getByRole("row").count()).toBeLessThan(60);
  await expect(grid.getByRole("columnheader", { name: "이름", exact: true })).toHaveAttribute("aria-sort", "ascending");
  // The head's sort readout names the order the header sorts by.
  await expect(admin.getByRole("combobox", { name: ko["uiLongTable.sort"], exact: true })).toHaveValue("name");

  const hired = grid.getByRole("columnheader", { name: "입사일", exact: true });
  const sorted = admin.waitForResponse(r => {
    const url = new URL(r.url());
    return url.pathname === "/api/v1/employees" && url.searchParams.get("sort") === "hire_date";
  });
  await hired.click();
  expect((await sorted).ok()).toBeTruthy();
  await expect(hired).toHaveAttribute("aria-sort", "ascending");
  await expect(admin).toHaveURL(/sort=hire_date/);
  await hired.focus();
  await hired.press("Enter");
  await expect(hired).toHaveAttribute("aria-sort", "descending");
  await expect(admin).toHaveURL(/sort=-hire_date/);
  await reloadAndWait(admin);
  await expect(hired).toHaveAttribute("aria-sort", "descending");

  // The second page must use the cursor returned by this order, never an offset.
  const ascending = admin.waitForResponse(r => {
    const url = new URL(r.url());
    return url.pathname === "/api/v1/employees" && url.searchParams.get("sort") === "employee_number";
  });
  await grid.getByRole("columnheader", { name: "사번", exact: true }).click();
  expect((await ascending).ok()).toBeTruthy();
  const descending = admin.waitForResponse(r => {
    const url = new URL(r.url());
    return url.pathname === "/api/v1/employees" && url.searchParams.get("sort") === "-employee_number";
  });
  // Later pages are read ahead in idle moments as well as on scroll: collect them from the click on.
  const later: URL[] = [];
  admin.on("request", r => {
    const url = new URL(r.url());
    if (url.pathname === "/api/v1/employees" && (url.searchParams.has("cursor") || url.searchParams.has("offset"))) later.push(url);
  });
  await grid.getByRole("columnheader", { name: "사번", exact: true }).click();
  const firstPage = await (await descending).json();
  expect(firstPage.next_cursor).toBeTruthy();
  await grid.evaluate(el => { el.scrollTop = el.scrollHeight; });
  await expect.poll(() => later.some(url => url.searchParams.get("cursor") === firstPage.next_cursor)).toBe(true);
  expect(later.filter(url => url.searchParams.get("sort") === "-employee_number").some(url => url.searchParams.has("offset"))).toBeFalsy();
  // The list reads on with no range readout: the index bar shows only the filter's total.
  await expect(admin.getByRole("region", { name: t("people.index.label"), exact: true }).getByText(t("people.index.total", { total: 2000 }), { exact: true })).toBeVisible();

  for (const width of [1440, 390]) {
    await admin.setViewportSize({ width, height: 900 });
    await forgetResize(admin);
    await grid.evaluate(el => { el.scrollTop = 0; el.scrollLeft = 0; });
    await expect(grid.getByText("D-2000", { exact: true })).toBeVisible();
    await fits(admin, `directory ${width}`);
    await expectAccessible(admin, `directory sorted ${width}`);
    for (const theme of ["light", "dark"]) {
      await admin.locator("html").evaluate((el, value) => { el.dataset.theme = value; }, theme);
      await info.attach(`people-${width}-${theme}`, { body: await admin.screenshot({ fullPage: true }), contentType: "image/png" });
    }
  }
  await grid.getByText("D-2000", { exact: true }).click();
  await openPaneRecord(admin);
  for (const width of [1440, 390]) {
    await admin.setViewportSize({ width, height: 900 });
    await forgetResize(admin);
    await expect(admin.getByRole("heading", { level: 1 })).toContainText("가상직원2000");
    await fits(admin, `personnel card ${width}`);
    await expectAccessible(admin, `personnel card ${width}`);
    for (const theme of ["light", "dark"]) {
      await admin.locator("html").evaluate((el, value) => { el.dataset.theme = value; }, theme);
      await info.attach(`card-${width}-${theme}`, { body: await admin.screenshot({ fullPage: true }), contentType: "image/png" });
    }
  }
  await admin.context().close();
});

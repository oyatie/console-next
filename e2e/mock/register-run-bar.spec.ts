// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { id } from "./fixtures";
import { setupConsoleSaeonPeople } from "./people-saeon";
import { mockRoute } from "./route";
import { SAEON_HERO_ID, saeonEmployeeDetail } from "./saeon";

test.beforeAll(() => loadCatalog("ko"));

for (const [width, height] of [[960, 540], [960, 700], [1024, 768], [1280, 620]] as const) {
  test(`the field typed into and what stands under it are clear of the page's action bar at ${width}x${height}`, async ({ page }, info) => {
    await page.setViewportSize({ width, height });
    const { unexpected } = await setupConsoleSaeonPeople(page, { theme: "light" });
    let made = 0;
    await mockRoute(page, "post", "/api/v1/employees", request => {
      const { name } = request.postDataJSON() as { name: string };
      const detail = saeonEmployeeDetail(SAEON_HERO_ID);
      return { status: 201, json: { ...detail, warnings: [], employee: { ...detail.employee, id: id(9600 + made), name, employee_number: `1094${made++}` } } };
    });
    await page.goto("/people/run");
    const cell = (n: number, field: "birth" | "hire" | "name" | "pay" | "position" | "type") => page.getByLabel(t("register.run.cell", { n, field: t(`register.run.col.${field}`) }), { exact: true });
    // Tab goes through the row; each field on its way is seen, with its tag or its error.
    const hidden = async (n: number) => {
      const found: string[] = [];
      await cell(n, "name").focus();
      for (;;) {
        const seen = await page.evaluate(() => {
          const field = document.activeElement!, row = field.closest("tbody tr:last-child");
          if (!row) return null;
          const under = [...field.closest("td")!.querySelectorAll("[class*=tag], [role=alert]")];
          const page = document.getElementById("main")!.getBoundingClientRect();
          return [field, ...under].filter(shown => {
            const { left, right, bottom } = shown.getBoundingClientRect();
            const over = document.elementFromPoint((left + right) / 2, bottom - 2);
            return bottom > page.bottom || !over || !shown.closest("td")!.contains(over);
          }).map(shown => shown.getAttribute("aria-label") ?? shown.textContent ?? "");
        });
        if (!seen) return found;
        found.push(...seen);
        await page.keyboard.press("Tab");
      }
    };
    for (let n = 1; n <= 6; n += 1) {
      await cell(n, "name").fill(`Person ${n}`);
      await cell(n, "birth").fill("1988-08-28");
      await cell(n, "hire").fill("2028-08-28");
      if (n === 6) {
        await cell(n, "type").selectOption("REGULAR");
        await cell(n, "position").fill("Staff");
        await cell(n, "pay").fill("3200000");
        for (const field of ["hire", "type", "position", "pay"] as const) await page.getByRole("button", { name: new RegExp(`^${t(`register.run.col.${field}`)}`) }).click();
      }
      await cell(n, "name").focus();
      await page.keyboard.press("ControlOrMeta+Enter");
      await expect(cell(n + 1, "name")).toBeFocused();
    }
    expect(await hidden(7)).toEqual([]);
    await page.screenshot({ path: info.outputPath("carried.png") });
    await cell(7, "hire").fill("2028-13-45");
    await cell(7, "name").focus();
    await page.keyboard.press("ControlOrMeta+Enter");
    await expect(page.getByRole("alert").filter({ hasText: t("register.field.name") })).toBeVisible();
    expect(await hidden(7)).toEqual([]);
    await cell(7, "hire").focus();
    await page.screenshot({ path: info.outputPath("refused.png") });
    expect(unexpected).toEqual([]);
  });
}

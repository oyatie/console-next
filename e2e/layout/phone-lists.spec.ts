// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { atPhoneWidth, expectAccessible, fits } from "../a11y";
import { go, registerEmployee, reloadAndWait } from "../flows";
import { staffedTenant } from "../setup-flows";
import { forgetResize } from "../stability";

test("people cards at 390px keep sorting, selection, focus and the open record through rotation", { tag: ["@hr", "@regression"] }, async ({ browser }) => {
  const { admin } = await staffedTenant(browser, "phone-lists", "모바일상사");
  await registerEmployee(admin, { name: "김모바일", number: "MOB-0001", position: "사원" });
  await registerEmployee(admin, { name: "박모바일", number: "MOB-0002", position: "사원" });
  await admin.setViewportSize({ width: 1280, height: 720 });
  await go(admin, "/people");
  const grid = admin.getByRole("grid", { name: "직원", exact: true });
  const row = grid.getByRole("row").filter({ hasText: "MOB-0001" });
  await expect(row).toBeVisible();
  // m6 regression: the phone mechanism must leave every desktop column's budget intact.
  const widths = await grid.getByRole("columnheader").evaluateAll((cells) => cells.map((cell) => cell.getBoundingClientRect().width));
  await atPhoneWidth(admin, async () => {
    await expect(grid).toHaveAttribute("data-layout", "cards");
    const sort = admin.getByRole("combobox", { name: "정렬", exact: true });
    await expect(sort).toBeVisible();
    // The field is chosen by its label; the order button names the field and the order in force.
    await sort.selectOption({ label: "사번" });
    await expect(admin).toHaveURL(/sort=employee_number/);
    await admin.getByRole("button", { name: "사번 · 오름차순", exact: true }).click();
    await expect(admin).toHaveURL(/sort=-employee_number/);
    await expect(grid.getByRole("rowheader").first()).toContainText("MOB-0002");
    await reloadAndWait(admin);
    await expect(sort).toHaveValue("employee_number");
    await expect(admin.getByRole("button", { name: "사번 · 내림차순", exact: true })).toBeVisible();
    await expect(grid.getByRole("rowheader").first()).toContainText("MOB-0002");
    await fits(admin, "/people");
    await expect(row.getByText("MOB-0001", { exact: true })).toBeVisible();
    await expect(row.getByText("김모바일", { exact: true })).toBeVisible();
    await row.focus();
    await row.press("Space");
    await expect(row).toHaveAttribute("aria-selected", "true");
    await row.press("Enter");
    const panel = admin.getByRole("complementary", { name: "직원 상세" });
    await expect(panel).toBeVisible();
    await expectAccessible(admin, "/people cards and open record");
    // The pane is titled with the name; the record under it carries the number.
    const heading = panel.getByRole("heading", { name: "김모바일", exact: true, level: 2 });
    await expect(heading).toBeVisible();
    await expect(panel.getByText("MOB-0001", { exact: true })).toBeVisible();
    // At one column the record opens on its way back to the list.
    await expect(panel.getByRole("button", { name: "돌아가기", exact: true })).toBeFocused();
    await expect(grid).toBeHidden();
    await admin.setViewportSize({ width: 844, height: 390 });
    await forgetResize(admin);
    // Beside the open record, the list still has only a narrow column in landscape. The way back is not drawn there,
    // so focus stays in the record on its title.
    await expect(grid).toHaveAttribute("data-layout", "cards");
    await expect(row).toHaveAttribute("aria-selected", "true");
    await expect(heading).toBeFocused();
    await admin.setViewportSize({ width: 390, height: 844 });
    await forgetResize(admin);
    await expect(grid).toBeHidden();
    await expect(heading).toBeFocused();
    await heading.press("Escape");
    await expect(panel).toBeHidden();
    await expect(grid).toHaveAttribute("data-layout", "cards");
    await expect(row).toHaveAttribute("aria-selected", "true");
    await expect(row).toBeFocused();
  });
  await expect(grid).toHaveAttribute("data-layout", "rows");
  expect(await grid.getByRole("columnheader").evaluateAll((cells) => cells.map((cell) => cell.getBoundingClientRect().width))).toEqual(widths);
});

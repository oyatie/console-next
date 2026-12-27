// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as expectElement } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtMonth } from "@console/i18n/format";
import { mountGalleryEntry, scanWcag22Matrix, type MountedGallery } from "../../lib/gallery-browser-test";
import { fmtLongDay, typedProblem } from "../date/date-text";
import { parseTyped } from "../date/days";

let mounted: MountedGallery;

beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountGalleryEntry({
    name: "period-stepper",
    entryPath: "/apps/web/src/ui/period-stepper/period-stepper.gallery.tsx",
    readySelector: "[data-period-stepper-gallery]",
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

for (const [index, unit] of ["day", "week", "month", "year"].entries()) {
  test(`${unit} arrows and current-period jump update a controlled value by keyboard`, async () => {
    const { page } = mounted;
    await page.setViewportSize({ width: 390, height: 900 });
    const period = stepper(index);
    const text = period.locator("strong"), buttons = period.getByRole("button");
    await expectElement(text).toBeVisible();
    const current = await text.innerText();
    await buttons.nth(0).focus();
    await page.keyboard.press("Enter");
    await expectElement(text).not.toHaveText(current);
    await buttons.nth(2).focus();
    await page.keyboard.press("Space");
    await expectElement(text).toHaveText(current);
    await buttons.nth(0).click();
    await expectElement(text).not.toHaveText(current);
    await buttons.nth(3).click();
    await expectElement(text).toHaveText(current);
  });
}

const stepper = (index: number) => mounted.page.getByRole("group", { name: t("attendance.period.label"), exact: true }).nth(index);

/** Opens the picker by the date between the arrows. */
async function openPicker(index: number) {
  const { page } = mounted;
  await page.setViewportSize({ width: 1280, height: 900 });
  const period = stepper(index);
  await period.locator("strong").click();
  return { page, period, text: period.locator("strong"), dialog: page.getByRole("dialog") };
}

test("a day far away is one press and a typed date, or two presses in the calendar", async () => {
  const { page, period, text, dialog } = await openPicker(0);
  await expectElement(dialog.getByRole("textbox")).toBeFocused();
  await page.keyboard.type("2024.2.30");
  await page.keyboard.press("Enter");
  await expectElement(dialog.getByRole("alert")).toHaveText(typedProblem(parseTyped("2024.2.30"))!);
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type("20241204");
  await page.keyboard.press("Enter");
  await expectElement(dialog).toBeHidden();
  await expectElement(text).toHaveText(fmtLongDay("2024-12-04"));
  await expectElement(period.getByRole("button").nth(1)).toBeFocused();
  await text.click();
  await dialog.getByRole("grid").getByText("9", { exact: true }).click();
  await expectElement(text).toHaveText(fmtLongDay("2024-12-09"));
  await text.click();
  await page.keyboard.press("Escape");
  await expectElement(dialog).toBeHidden();
  await expectElement(text).toHaveText(fmtLongDay("2024-12-09"));
});

test("a week is chosen by any of its days", async () => {
  const { page, text } = await openPicker(1);
  await page.keyboard.type("2026-12-10");
  await page.keyboard.press("Enter");
  await expectElement(text).toHaveText("2026. 12. 07. – 2026. 12. 13.");
});

test("a month of another year is three presses, a year two", async () => {
  const { text, dialog } = await openPicker(2);
  const year = Number((await text.innerText()).slice(0, 4));
  await dialog.getByRole("button", { name: t("attendanceHolidays.year.prev") }).click();
  await dialog.getByRole("button", { name: fmtMonth("2026-04", "name"), exact: true }).click();
  await expectElement(text).toHaveText(fmtMonth(`${year - 1}-04`));
  const years = stepper(3).locator("strong");
  await years.click();
  await dialog.getByRole("button", { name: t("attendanceHolidays.year", { year: String(year - 6) }) }).click();
  await expectElement(years).toHaveText(t("attendanceHolidays.year", { year: String(year - 6) }));
});

test("the picker keeps to the same limits as the arrows", async () => {
  const { page } = mounted;
  const period = page.locator("[data-period-stepper-gallery] [role=group]").nth(5);
  await period.locator("strong").click();
  const dialog = page.getByRole("dialog");
  await expectElement(dialog.getByRole("button", { name: fmtMonth("2026-12", "name"), exact: true })).toBeDisabled();
  await expectElement(dialog.getByRole("button", { name: t("attendanceHolidays.year.next") })).toBeDisabled();
  await dialog.getByRole("button", { name: t("attendanceHolidays.year.prev") }).click();
  await expectElement(dialog.getByRole("button", { name: fmtMonth("2026-10", "name"), exact: true })).toBeDisabled();
  await expectElement(dialog.getByRole("button", { name: t("attendanceHolidays.year.prev") })).toBeDisabled();
  await dialog.getByRole("button", { name: fmtMonth("2026-11", "name"), exact: true }).click();
  await expectElement(period.locator("strong")).toHaveText(fmtMonth("2025-11"));
});

test("the open pickers pass the accessibility checks and stay inside a phone's width", async () => {
  const { page } = mounted;
  for (const index of [0, 2, 3]) {
    await page.setViewportSize({ width: 390, height: 844 });
    await stepper(index).locator("strong").click();
    const dialog = page.getByRole("dialog");
    await expectElement(dialog).toBeVisible();
    if (index === 0) await expectElement(dialog.getByRole("grid")).toBeVisible();
    const box = (await dialog.boundingBox())!;
    expect(box.x).toBeGreaterThanOrEqual(0);
    expect(box.x + box.width).toBeLessThanOrEqual(390);
    expect(await scanWcag22Matrix(page)).toEqual([]);
    await page.keyboard.press("Escape");
    await expectElement(dialog).toBeHidden();
  }
}, 60_000);

test("PeriodStepper passes WCAG 2.2 AA axe checks and matches boxed heights across desk and phone", async () => {
  const { page } = mounted;
  expect(await scanWcag22Matrix(page)).toEqual([]);

  const boxed = page.locator('[data-variant="boxed"]');
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.evaluate(() => {
    document.documentElement.dataset.experience = "console";
    document.documentElement.dataset.theme = "light";
  });
  const deskBox = await boxed.boundingBox();
  expect(deskBox).not.toBeNull();
  expect(deskBox!.height).toBeCloseTo(24, 0);

  await page.setViewportSize({ width: 390, height: 844 });
  const phoneBox = await boxed.boundingBox();
  expect(phoneBox).not.toBeNull();
  expect(phoneBox!.height).toBeCloseTo(44, 0);
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  expect(overflow).toBe(0);
});

// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as expectElement } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate, fmtMonth } from "@console/i18n/format";
import { mountGalleryEntry, scanWcag22Matrix, type MountedGallery } from "../../lib/gallery-browser-test";
import { typedProblem } from "../date/date-text";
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
    const day = unit === "day", text = day ? period.getByRole("textbox") : period.locator("strong");
    const buttons = period.getByRole("button").and(period.locator(`:not([aria-label="${t("uiDate.calendar.open")}"])`));
    await expectElement(text).toBeVisible();
    const current = day ? await text.inputValue() : await text.innerText();
    const shows = (it: typeof text) => day ? expectElement(it).toHaveValue(current) : expectElement(it).toHaveText(current);
    const moved = (it: typeof text) => day ? expectElement(it).not.toHaveValue(current) : expectElement(it).not.toHaveText(current);
    await buttons.nth(0).focus();
    await page.keyboard.press("Enter");
    await moved(text);
    await buttons.nth(day ? 1 : 2).focus();
    await page.keyboard.press("Space");
    await shows(text);
    await buttons.nth(0).click();
    await moved(text);
    await buttons.nth(day ? 2 : 3).click();
    await shows(text);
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

test("a week is chosen by a date typed after one press, or by any of its days in the calendar", async () => {
  const { page, period, text, dialog } = await openPicker(1);
  await expectElement(dialog.getByRole("textbox")).toBeFocused();
  await page.keyboard.type("2024.2.30");
  await page.keyboard.press("Enter");
  await expectElement(dialog.getByRole("alert")).toHaveText(typedProblem(parseTyped("2024.2.30"))!);
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type("20261210");
  await page.keyboard.press("Enter");
  await expectElement(dialog).toBeHidden();
  await expectElement(text).toHaveText("2026. 12. 07. – 2026. 12. 13.");
  await expectElement(period.getByRole("button").nth(1)).toBeFocused();
  await text.click();
  await dialog.getByRole("grid").getByText("17", { exact: true }).click();
  await expectElement(text).toHaveText("2026. 12. 14. – 2026. 12. 20.");
  await text.click();
  await page.keyboard.press("Escape");
  await expectElement(dialog).toBeHidden();
  await expectElement(text).toHaveText("2026. 12. 14. – 2026. 12. 20.");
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
  for (const index of [1, 2, 3]) {
    await page.setViewportSize({ width: 390, height: 844 });
    await stepper(index).locator("strong").click();
    const dialog = page.getByRole("dialog");
    await expectElement(dialog).toBeVisible();
    if (index === 1) await expectElement(dialog.getByRole("grid")).toBeVisible();
    const box = (await dialog.boundingBox())!;
    expect(box.x).toBeGreaterThanOrEqual(0);
    expect(box.x + box.width).toBeLessThanOrEqual(390);
    expect(await scanWcag22Matrix(page)).toEqual([]);
    await page.keyboard.press("Escape");
    await expectElement(dialog).toBeHidden();
  }
}, 60_000);

test("a day further off is typed, or picked in the calendar, and what is no date changes nothing", async () => {
  const { page } = mounted;
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.evaluate(() => { document.documentElement.dataset.experience = "console"; });
  const period = page.getByRole("group", { name: t("attendance.period.label"), exact: true }).first(), field = period.getByRole("textbox", { name: t("uiDate.calendar.label"), exact: true });
  // Entered by a press or by the Tab key, the next key replaces the date.
  const enter = [() => field.click(), async () => { await period.getByRole("button").first().focus(); await page.keyboard.press("Tab"); }];
  for (const [i, day] of ["2026-12-22", "2026-12-21"].entries()) {
    await enter[i]!();
    await page.keyboard.type(day);
    await page.keyboard.press("Enter");
    await field.blur();
    await expectElement(field).toHaveValue(fmtDate(day, { weekday: "short" }));
  }
  // What is no date stays there, marked and chosen whole, with the reason under it: the next keys replace it.
  const before = await period.boundingBox();
  await field.click();
  await page.keyboard.type("21st");
  await page.keyboard.press("Enter");
  await expectElement(field).toHaveValue("21st");
  await expectElement(field).toHaveAttribute("aria-invalid", "true");
  await expectElement(period.getByRole("alert")).toHaveText(t("uiDate.bad.format"));
  await expectElement(period.getByRole("alert")).toBeInViewport({ ratio: 1 });
  expect(await period.boundingBox()).toEqual(before);
  await page.keyboard.type("2026-12-20");
  await expectElement(field).toHaveValue("2026-12-20");
  await expectElement(period.getByRole("alert")).toHaveCount(0);
  await page.keyboard.press("Enter");
  await field.fill("21st");
  await page.keyboard.press("Enter");
  await field.blur();
  await expectElement(field).toHaveValue(fmtDate("2026-12-20", { weekday: "short" }));
  await field.click();
  await page.keyboard.type("2026-12-21");
  await field.blur();
  await field.fill("21st");
  await field.blur();
  await expectElement(field).toHaveValue(fmtDate("2026-12-21", { weekday: "short" }));
  await period.getByRole("button", { name: t("uiDate.calendar.open"), exact: true }).click();
  await page.getByRole("dialog").getByText("14", { exact: true }).click();
  await expectElement(field).toHaveValue(fmtDate("2026-12-14", { weekday: "short" }));
  // The whole date is read, at both widths.
  for (const width of [1440, 390]) {
    await page.setViewportSize({ width, height: 900 });
    expect(await field.evaluate((input: HTMLInputElement) => input.scrollWidth - input.clientWidth)).toBeLessThanOrEqual(0);
  }
});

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

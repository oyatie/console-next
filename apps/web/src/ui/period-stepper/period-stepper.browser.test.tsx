// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as expectElement } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { mountGalleryEntry, scanWcag22Matrix, type MountedGallery } from "../../lib/gallery-browser-test";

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
    const period = page.getByRole("group", { name: t("attendance.period.label"), exact: true }).nth(index);
    const day = unit === "day", text = day ? period.getByRole("textbox") : period.locator("strong");
    const buttons = period.getByRole("button").and(period.locator(`:not([aria-label="${t("uiDate.calendar.open")}"])`));
    await expectElement(text).toBeVisible();
    const current = day ? await text.inputValue() : await text.innerText();
    const shows = (it: typeof text) => day ? expectElement(it).toHaveValue(current) : expectElement(it).toHaveText(current);
    const moved = (it: typeof text) => day ? expectElement(it).not.toHaveValue(current) : expectElement(it).not.toHaveText(current);
    await buttons.nth(0).focus();
    await page.keyboard.press("Enter");
    await moved(text);
    await buttons.nth(1).focus();
    await page.keyboard.press("Space");
    await shows(text);
    await buttons.nth(0).click();
    await moved(text);
    await buttons.nth(2).click();
    await shows(text);
  });
}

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

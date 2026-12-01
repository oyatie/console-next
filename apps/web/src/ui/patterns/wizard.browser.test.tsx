// SPDX-License-Identifier: LicenseRef-Proprietary
import { tg } from "@console/i18n/gallery";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expectFitsViewport, expectPatternMatrixClean, openPatternFixture, setConsoleViewport } from "./pattern-browser-helpers";
import type { MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;

beforeAll(async () => {
  mounted = await openPatternFixture("wizard");
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

test("Wizard pattern passes WCAG 2.2 AA matrix, fits 390px and 320px, and advances/completes steps cleanly", async () => {
  const { page } = mounted;
  await expectPatternMatrixClean(page);
  await expectFitsViewport(page, 320);

  await setConsoleViewport(page, 1440, 900);
  const stepList = page.getByRole("list", { name: tg("pat.wizard.stepsLabel") });
  expect(await stepList.locator('[aria-current="step"]').textContent()).toContain(tg("pat.wizard.stepBasics"));

  await page.getByRole("button", { name: tg("pat.wizard.next"), exact: true }).click();
  expect(await stepList.locator('[aria-current="step"]').textContent()).toContain(tg("pat.wizard.stepCert"));

  await page.getByRole("button", { name: tg("pat.wizard.back"), exact: true }).click();
  expect(await stepList.locator('[aria-current="step"]').textContent()).toContain(tg("pat.wizard.stepBasics"));

  await page.getByRole("button", { name: tg("pat.wizard.next"), exact: true }).click();
  await page.getByRole("button", { name: tg("pat.wizard.next"), exact: true }).click();
  expect(await stepList.locator('[aria-current="step"]').textContent()).toContain(tg("pat.wizard.stepReview"));

  const commit = page.getByRole("button", { name: tg("pat.wizard.commit"), exact: true });
  await commit.click();
  expect(await commit.getAttribute("data-submitted")).toBe("1");
  await page.getByText(tg("pat.wizard.submitted")).waitFor();
}, 45_000);

// A full-page wizard's foot stays at the viewport's foot while its body runs past it, so a body that grows after it is
// drawn (a result read, a preview) never pushes the actions out of view.
test("a sticky action bar stays docked at the viewport foot while the body runs past it", async () => {
  const { page } = mounted;
  await setConsoleViewport(page, 1440, 900);
  await page.evaluate(() => {
    const filler = document.createElement("div");
    filler.style.blockSize = "3000px";
    filler.dataset.filler = "";
    document.querySelector("[data-pattern=wizard] section")?.append(filler);
  });
  const bar = page.locator("[data-pattern=wizard] [data-sticky]");
  const box = await bar.boundingBox();
  const vh = page.viewportSize()!.height;
  expect(box, "the bar is drawn").not.toBeNull();
  expect(box!.y + box!.height).toBeLessThanOrEqual(vh);
  expect(box!.y).toBeGreaterThan(0);
  await page.evaluate(() => document.querySelector("[data-filler]")?.remove());
}, 45_000);

// At phone width the Console draws a wizard's actions in the flow after its body: docked, the wrapped full-width
// buttons would cover the small viewport's content.
test("at phone width a wizard's actions stay in the flow after a body that runs past the viewport", async () => {
  const { page } = mounted;
  await setConsoleViewport(page, 390, 844);
  await page.evaluate(() => {
    const filler = document.createElement("div");
    filler.style.blockSize = "3000px";
    filler.dataset.filler = "";
    document.querySelector("[data-pattern=wizard] section")?.append(filler);
    window.scrollTo(0, 0);
  });
  const box = await page.locator("[data-pattern=wizard] [data-sticky]").boundingBox();
  expect(box, "the bar is drawn").not.toBeNull();
  expect(box!.y).toBeGreaterThanOrEqual(page.viewportSize()!.height);
  await page.evaluate(() => document.querySelector("[data-filler]")?.remove());
}, 45_000);

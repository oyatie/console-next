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

// Tab down a body, then a side column, that runs past the docked bar: each focused control stops above it, never behind
// it. A bar that grows over the control in use (a refusal's line) scrolls it clear.
test.each(["section", "aside"])("keyboard focus in a wizard's %s stays clear of the docked action bar", async host => {
  const { page } = mounted;
  await setConsoleViewport(page, 1440, 420);
  await page.evaluate(host => {
    const wizard = document.querySelector("[data-pattern=wizard]")!;
    const main = Object.assign(wizard.parentElement!, { id: "main" });
    main.style.cssText = "height: calc(100dvh - var(--frame-top) - var(--frame-bottom)); overflow: auto";
    const line = (text: string) => {
      const p = Object.assign(document.createElement("p"), { className: "focus-line" });
      p.append(Object.assign(document.createElement("button"), { textContent: text }));
      return p;
    };
    for (let n = 1; n <= 20; n++) wizard.querySelector(host)!.append(line(`focus ${n}`));
    if (host === "aside") for (let n = 1; n <= 30; n++) wizard.querySelector("section")!.append(line(`body ${n}`));
  }, host);
  const stop = () => page.evaluate(() => {
    const focus = document.activeElement!;
    return { name: focus.textContent, behind: Math.round(focus.getBoundingClientRect().bottom - document.querySelector("[data-pinned-bar]")!.getBoundingClientRect().top) };
  });
  await page.getByRole("button", { name: "focus 1", exact: true }).focus();
  const covered: string[] = [];
  for (let n = 2; n <= 20; n++) {
    await page.keyboard.press("Tab");
    const at = await stop();
    expect(at.name).toBe(`focus ${n}`);
    if (at.behind > 0) covered.push(`${at.name} by ${at.behind}`);
  }
  expect(covered).toEqual([]);
  await page.evaluate(() => {
    const refusal = Object.assign(document.createElement("div"), { className: "focus-line" });
    refusal.style.height = "60px";
    document.querySelector("[data-pinned-bar]")!.append(refusal);
  });
  await expect.poll(async () => (await stop()).behind).toBeLessThanOrEqual(0);
  await page.evaluate(() => {
    document.querySelectorAll(".focus-line").forEach(line => line.remove());
    document.getElementById("main")!.removeAttribute("style");
  });
}, 45_000);

// Only what ends behind a bar that grew is scrolled clear: a click on the blank part of a section taller than the page
// gives that section the focus, and the page stays where it was read.
test("a docked bar that grows moves a field it covers in part, never a section that runs on past it", async () => {
  const { page } = mounted;
  await setConsoleViewport(page, 1440, 420);
  const scrolled = await page.evaluate(async () => {
    const wizard = document.querySelector("[data-pattern=wizard]")!;
    const bar = wizard.querySelector<HTMLElement>("[data-pinned-bar]")!;
    const main = Object.assign(wizard.parentElement!, { id: "main" });
    main.style.cssText = "height: calc(100dvh - var(--frame-top) - var(--frame-bottom)); overflow: auto";
    const tall = Object.assign(document.createElement("section"), { tabIndex: -1 });
    tall.style.height = "900px";
    const field = document.createElement("input");
    const after = document.createElement("div");
    after.style.height = "900px";
    wizard.querySelector("section")!.append(tall, field, after);
    const ends = (el: Element) => el.getBoundingClientRect().bottom - bar.getBoundingClientRect().top;
    // The bar grows by a 20 px line over `el`, which ended `gap` px below the bar's top edge: how far the page moved.
    const grow = async (el: HTMLElement, gap: number) => {
      el.focus({ preventScroll: true });
      main.scrollTop += ends(el) - gap;
      const from = main.scrollTop;
      const line = document.createElement("div");
      line.style.height = "20px";
      bar.append(line);
      for (let n = 0; n < 4; n++) await new Promise(requestAnimationFrame);
      const seen = { moved: Math.round(main.scrollTop - from), behind: Math.round(ends(el)) };
      line.remove();
      for (let n = 0; n < 4; n++) await new Promise(requestAnimationFrame);
      return seen;
    };
    // The section starts 100 px above the bar, in view: the case a scroll into view throws to the page's top.
    const seen = { tall: await grow(tall, 800), field: await grow(field, -5) };
    [tall, field, after].forEach(el => el.remove());
    main.removeAttribute("style");
    return seen;
  });
  expect(scrolled.tall.moved).toBe(0);
  expect(scrolled.tall.behind).toBeGreaterThan(800);
  expect(scrolled.field.moved).toBeGreaterThanOrEqual(15);
  expect(scrolled.field.behind).toBeLessThanOrEqual(0);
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

// SPDX-License-Identifier: LicenseRef-Proprietary
import { barControl, shell, shellSelectors } from "../shell";
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { expectAccessible } from "../a11y";
import { failure, id, screenAccess, structure } from "../mock/fixtures";
import { mockRoute } from "../mock/route";
import { mockScreen } from "../mock/screen";
import { recordShifts } from "../stability";
import { screens } from "./registry";

test.beforeAll(() => loadCatalog("ko"));

for (const width of [1440, 390]) test(`shell: failed session restore keeps recovery controls at ${width}px @ui-state`, async ({ page }) => {
  await page.setViewportSize({ width, height: 900 });
  const fixture = await mockScreen(page, screens[2], "populated");
  const held = Promise.withResolvers<void>();
  await mockRoute(page, "post", "/api/v1/auth/token/refresh", async () => {
    await held.promise;
    return { status: 503, json: failure("service_unavailable") };
  });
  try {
    await page.goto("/org");
    await expect(shell(page).banner).toHaveAttribute("aria-busy", "true");
    await expect(shell(page).banner.getByRole("button")).toHaveCount(0);
    held.resolve();
    await expect(page.getByRole("main").getByRole("alert")).toContainText(t("common.read.sessionRestoreReason"));
    await expect(shell(page).banner).not.toHaveAttribute("aria-busy");
    await expect(await barControl(page, bar => bar.getByRole("combobox", { name: t("shell.locale"), exact: true }))).toBeVisible();
    await expect(page.getByRole("button", { name: t("shell.theme.toDark"), exact: true })).toBeVisible();
    await expect(page.getByRole("button", { name: t("shell.logout"), exact: true })).toBeVisible();
    await expect(page.getByRole("button", { name: t("common.retry"), exact: true })).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
    expect(fixture.unexpected).toEqual([]);
  } finally { held.resolve(); await page.close(); fixture.release(); }
});

for (const width of [1440, 1024, 390]) test(`org: normal fonts never move painted controls at ${width}px @ui-state`, async ({ page }) => {
  await page.setViewportSize({ width, height: 900 });
  await page.addInitScript(banner => {
    const previous = new WeakMap<Element, { text: string | null; x: number; y: number }>();
    const moves: string[] = [];
    Object.assign(window, { fontControlMoves: moves });
    const sample = () => {
      for (const el of document.querySelectorAll(`${banner} button, ${banner} a, ${banner} select, main .page__head button, main section[aria-label] input, main section[aria-label] button`)) {
        const r = el.getBoundingClientRect();
        if (!r.width || !r.height) continue;
        const before = previous.get(el);
        const now = { text: el.textContent, x: r.x, y: r.y };
        if (before && before.text === now.text && (Math.abs(now.x - before.x) > 0.5 || Math.abs(now.y - before.y) > 0.5)) moves.push(`${now.text}: ${before.x},${before.y} → ${now.x},${now.y}`);
        previous.set(el, now);
      }
      requestAnimationFrame(sample);
    };
    requestAnimationFrame(sample);
  }, shellSelectors().banner);
  await page.addInitScript(recordShifts);
  const fixture = await mockScreen(page, screens[2], "populated");
  try {
    // Natural font requests: the late-font cases below intentionally hold them.
    await page.goto("/org");
    await expect(page.getByRole("tree")).toBeVisible();
    await page.evaluate(() => document.fonts.ready);
    await expectAccessible(page, `org: normal fonts at ${width}px`);
    await page.evaluate(() => new Promise<void>(done => requestAnimationFrame(() => requestAnimationFrame(() => done()))));
    expect(await page.evaluate(() => (window as unknown as { fontControlMoves: string[] }).fontControlMoves)).toEqual([]);
    expect(fixture.unexpected).toEqual([]);
  } finally { await page.close(); fixture.release(); }
});


test("org: a short setup canvas keeps its workplace selectable @ui-state", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  const fixture = await mockScreen(page, screens[2], "populated");
  await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: screenAccess("/org", "SETUP") });
  const tree = structure(1);
  tree.phase = "SETUP";
  await mockRoute(page, "get", "/api/v1/legal-entities/{entityId}", { status: 404, json: failure("not_found") });
  const entity = tree.entities[0]!, workplace = entity.children[0]!;
  workplace.children = [];
  entity.children.push({ ...workplace, id: id(5), name: `${workplace.name} 2` });
  await mockRoute(page, "get", "/api/v1/org-structure", { status: 200, json: tree });
  try {
    await page.goto("/org");
    const site = page.getByRole("treeitem", { name: new RegExp(`^${workplace.name},`) });
    await expect(site).toBeVisible();
    const find = page.getByRole("searchbox", { name: t("structure.find.label"), exact: true });
    await find.fill(workplace.name);
    await find.press("Enter");
    await expect(site).toHaveAttribute("data-s", /\bnow\b/);
    await find.press("Escape");
    const contained = await site.evaluate(el => {
      const canvas = el.closest("section[aria-label]")!;
      const style = getComputedStyle(canvas);
      return { node: el.getBoundingClientRect().toJSON(), canvas: canvas.getBoundingClientRect().toJSON(),
        tolerance: Math.max(parseFloat(style.borderLeftWidth), parseFloat(style.borderTopWidth), 1 / devicePixelRatio) };
    });
    expect(contained.node.x).toBeGreaterThanOrEqual(contained.canvas.x - contained.tolerance);
    expect(contained.node.y).toBeGreaterThanOrEqual(contained.canvas.y - contained.tolerance);
    expect(contained.node.right).toBeLessThanOrEqual(contained.canvas.right + contained.tolerance);
    expect(contained.node.bottom).toBeLessThanOrEqual(contained.canvas.bottom + contained.tolerance);
    await site.click({ trial: true, timeout: 5000 });
    await site.click({ timeout: 5000 });
    await expect(site).toHaveAttribute("aria-selected", "true");
    expect(fixture.unexpected).toEqual([]);
  } finally { await page.close(); fixture.release(); }
});

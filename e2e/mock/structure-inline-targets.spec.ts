// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type Page } from "@playwright/test";
import { i18n, loadCatalog, t } from "@console/i18n";
import { expectAxe, fits } from "../a11y";
import { test } from "../locale-fixture";
import { box } from "../structure-flows";
import { orgPanelReads, orgWorkReads } from "./org-work";
import { authz } from "./fixtures";
import { mockRoute } from "./route";
import { mockScreen } from "./screen";
import { screens } from "../states/registry";

test.beforeAll(() => loadCatalog("ko"));

async function openChart(page: Page) {
  const fixture = await mockScreen(page, screens[2], "populated");
  await orgPanelReads(page);
  const { tree } = await orgWorkReads(page, "operating");
  await mockRoute(page, "get", "/api/v1/me/authz", { status: 200, json: { ...authz,
    capabilities: [...authz.capabilities, { feature: "org_change_draft", permission: "allow", branch_scope: { kind: "all" }, org_wide: true, scoped: false }],
  } });
  return { fixture, tree };
}

test("an opened chart menu takes the toolbar from the selection", { tag: "@webkit-pr" }, async ({ page }) => {
  const { fixture, tree } = await openChart(page);
  const entity = tree.entities[0]!;
  const parent = entity.children[0]!;
  try {
    await page.goto("/org");
    await box(page, parent.name).click();
    await expect(box(page, entity.name)).toBeVisible();
    const selectedTools = page.getByRole("toolbar", { name: t("structure.tools.label", { name: parent.name }), exact: true });
    const foundTools = page.getByRole("toolbar", { name: t("structure.tools.label", { name: entity.name }), exact: true });
    await expect(selectedTools).toBeVisible();
    const find = page.getByRole("searchbox", { name: t("structure.find.label") });
    await find.fill(entity.name);
    await find.press("Enter");
    await expect(box(page, entity.name)).toHaveAttribute("data-s", /\bnow\b/);
    await expect(selectedTools).toBeHidden();
    await box(page, entity.name).hover();
    await expect(foundTools).toBeVisible();
    await find.press("Escape");
    await expect(selectedTools).toBeVisible();
    await box(page, entity.name).focus();
    await page.keyboard.press("Shift+F10");
    await expect(page.getByRole("menu")).toBeVisible();
    await expect(box(page, parent.name)).toHaveAttribute("aria-selected", "true");
    await expect(page.getByRole("toolbar")).toHaveCount(1);
    await expect(foundTools).toBeVisible();
    expect(fixture.unexpected).toEqual([]);
  } finally { await page.close(); fixture.release(); }
});

for (const width of [1280, 390]) for (const theme of ["light", "dark"]) {
  test(`inline department editor keeps one chart toolbar at ${width}px in ${theme}`, { tag: "@webkit-pr" }, async ({ page }, info) => {
    await page.setViewportSize({ width, height: width === 390 ? 844 : 720 });
    await page.addInitScript(value => localStorage.setItem("console.theme", value), theme);
    const { fixture, tree } = await openChart(page);
    const parent = tree.entities[0]!.children[0]!;
    parent.children = parent.children.slice(0, 1);
    tree.entities[0]!.chips = ["unverified"];
    for (const node of [tree.entities[0]!, parent, ...parent.children]) {
      node.headcount = 0;
      node.direct_headcount = 0;
    }
    try {
      await page.goto("/org");
      await box(page, parent.name).click();
      await page.keyboard.press("a");
      const field = page.getByRole("textbox", { name: t("structure.edit.addLabel", { parent: parent.name }), exact: true });
      await expect(field).toBeFocused();
      // A pan can leave the pointer over another box while keyboard focus stays in the editor.
      await box(page, tree.entities[0]!.name).dispatchEvent("pointerover");
      await expect(page.getByRole("toolbar")).toHaveCount(1);
      await expect(page.getByRole("toolbar", { name: t("structure.tools.label", { name: parent.name }), exact: true })).toBeVisible();
      await page.evaluate(() => document.fonts.ready);
      await expectAxe(page, "inline department editor");
      await fits(page, `inline department editor ${width} ${theme}`);
      await page.screenshot({ path: info.outputPath("inline-editor.png") });
      expect(fixture.unexpected).toEqual([]);
    } finally { await page.close(); fixture.release(); }
  });
}

for (const width of [1440, 390]) for (const locale of ["ko", "en"] as const) {
  test(`the department editor holds its controls and stays in reach at every zoom, ${width}px in ${locale}`, async ({ page }) => {
    await page.setViewportSize({ width, height: width === 390 ? 844 : 900 });
    await page.addInitScript(value => localStorage.setItem("console.locale", value), locale);
    const { fixture, tree } = await openChart(page);
    await loadCatalog(locale); i18n.set(locale);
    const name = tree.entities[0]!.children[0]!.name;
    const parent = page.getByRole("tree").getByRole("treeitem", { name: new RegExp(`^${name},`) });
    try {
      await page.goto("/org");
      await parent.click();
      await page.keyboard.press("a");
      const editor = page.locator("[data-s=edit]");
      await expect(editor.getByRole("textbox")).toBeFocused();
      await page.evaluate(() => Promise.allSettled([...document.fonts].map(face => face.load())));
      const whole = () => editor.evaluate(el => {
        const outer = el.getBoundingClientRect(), hint = el.querySelector("#name-box-hint")!.getBoundingClientRect();
        const canvas = el.closest("section")!.getBoundingClientRect();
        const bars = [...el.closest("section")!.querySelectorAll("[role=group]")].map(bar => bar.getBoundingClientRect());
        return {
          outside: [...el.querySelectorAll("input, button")].filter(control => {
            const r = control.getBoundingClientRect();
            return r.right > outer.right || r.bottom > outer.bottom || (r.bottom > hint.top && r.top < hint.bottom && r.right > hint.left && r.left < hint.right);
          }).map(control => control.textContent),
          cut: outer.left < canvas.left || outer.right > canvas.right || outer.top < canvas.top || hint.bottom > canvas.bottom,
          covered: bars.some(bar => outer.left < bar.right && outer.right > bar.left && outer.top < bar.bottom && hint.bottom > bar.top),
        };
      });
      await expect.poll(whole).toEqual({ outside: [], cut: false, covered: false });
      for (let i = 0; i < 6; i++) {
        await page.getByRole("button", { name: t("uiOrgCanvas.zoomOut"), exact: true }).click();
        await expect.poll(whole).toEqual({ outside: [], cut: false, covered: false });
      }
      await editor.getByRole("textbox").focus();
      await page.keyboard.press("Escape");
      await expect(editor).toHaveCount(0);
      await expect(parent).toBeFocused();
      expect(fixture.unexpected).toEqual([]);
    } finally { await page.close(); fixture.release(); }
  });
}

for (const selection of ["none", "root", "collapsed"] as const) {
  test(`chart hover actions remain available with ${selection} selection`, async ({ page }) => {
    const { fixture, tree } = await openChart(page);
    const entity = tree.entities[0]!;
    const parent = entity.children[0]!;
    try {
      await page.goto("/org");
      if (selection === "root") {
        const root = page.getByRole("tree", { name: /조직도$/ }).getByRole("treeitem", { name: /^전체/ });
        await root.click();
        await expect(root).toHaveAttribute("aria-selected", "true");
      } else if (selection === "collapsed") {
        await page.getByRole("button", { name: t("structure.node.expand", { name: parent.name, count: parent.children.length }), exact: true }).click();
        const dept = box(page, parent.children[0]!.name);
        await dept.click();
        await expect(dept).toHaveAttribute("aria-selected", "true");
        await page.getByRole("button", { name: t("structure.node.collapseLabel", { name: parent.name }), exact: true }).click();
        await expect(dept).toHaveCount(0);
      }
      // The clicks leave the real pointer on a box, and the browser re-sends pointerover to it when the layout shifts.
      await page.mouse.move(0, 0);
      for (const node of [parent, entity]) {
        await box(page, node.name).dispatchEvent("pointerover");
        await expect(page.getByRole("toolbar")).toHaveCount(1);
        await expect(page.getByRole("toolbar", { name: t("structure.tools.label", { name: node.name }), exact: true })).toBeVisible();
      }
      expect(fixture.unexpected).toEqual([]);
    } finally { await page.close(); fixture.release(); }
  });
}

test("clicking department details at the panel edge scrolls its focused field into view @ui-state", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 620 });
  const { fixture, tree } = await openChart(page);
  const dept = tree.entities[0]!.children[0]!.children[0]!;
  try {
    await page.goto(`/org?sel=${dept.id}`);
    const edit = page.getByRole("button", { name: t("orgUnit.details.title"), exact: true });
    await expect(edit).toBeVisible();
    await edit.evaluate(el => el.scrollIntoView({ block: "end" }));
    await edit.click();
    const head = page.getByRole("combobox", { name: t("orgUnit.fact.head"), exact: true });
    await expect(head).toBeFocused();
    await expect(head).toBeInViewport({ ratio: 1 });
    expect(fixture.unexpected).toEqual([]);
  } finally { await page.close(); fixture.release(); }
});

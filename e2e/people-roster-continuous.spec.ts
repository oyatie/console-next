// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { commitLabel } from "../apps/web/src/ui/composer/actions";
import { importPeople } from "./people-directory.fixture";
import { SETUP_DEPARTMENT, tenantInSetup, tenantWithExecutive } from "./setup-flows";
import { go, registerEmployee } from "./flows";
import { hrAct } from "./record";
import { sheet, todayPreset } from "./sheet";
import { expectStable, forgetResize } from "./stability";
import { addDepartments } from "./structure-flows";

test.beforeAll(() => loadCatalog("ko"));

const PEOPLE = 320;

// The list's box reaches the foot of the window: its own foot sits on the status bar, never mid-screen. With `to` the
// box's bottom is the list's foot (which rises above a docked receipt), else the grid's.
async function fillsHeight(page: Page, context: string, to: "grid" | "foot" = "grid") {
  const gap = await page.evaluate((to) => {
    const box = document.querySelector(to === "grid" ? '[role="grid"]' : '[data-pattern="list-record"] footer')!.getBoundingClientRect();
    const bar = document.querySelector('footer[data-surface="chrome"]')?.getBoundingClientRect();
    return (bar ? bar.top : innerHeight) - box.bottom;
  }, to);
  // Room for the list's own foot (one summary line) and nothing more.
  expect(gap, `${context}: space under the list`).toBeLessThanOrEqual(to === "grid" ? 48 : 8);
}

// Every employee number drawn whole: a clipped one reads as another number.
async function numbersWhole(page: Page, context: string) {
  const clipped = await page.getByRole("grid", { name: t("people.table"), exact: true }).locator('[role="rowheader"] .code').evaluateAll(cells =>
    cells.filter(cell => cell.scrollWidth > cell.clientWidth + 1 || cell.closest('[role="rowheader"]')!.scrollWidth > cell.closest('[role="rowheader"]')!.clientWidth + 1).map(cell => cell.textContent));
  expect(clipped, `${context}: clipped employee numbers`).toEqual([]);
}

test("the people list reads on by itself past the first page, fills the window and keeps every number whole", { tag: "@hr" }, async ({ browser }) => {
  test.setTimeout(600_000);
  const { admin } = await tenantWithExecutive(browser, "rostercont", "Continuous Roster Inc");
  await importPeople(admin, PEOPLE);
  const cursors: string[] = [];
  admin.on("request", r => {
    const url = new URL(r.url());
    if (url.pathname === "/api/v1/employees" && url.searchParams.has("cursor")) cursors.push(url.searchParams.get("cursor")!);
  });
  await admin.setViewportSize({ width: 1440, height: 900 });
  await forgetResize(admin);
  await go(admin, "/people");
  const grid = admin.getByRole("grid", { name: t("people.table"), exact: true });
  const indexBar = admin.getByRole("region", { name: t("people.index.label"), exact: true });
  await expect(indexBar.getByText(t("people.index.total", { total: PEOPLE }), { exact: true })).toBeVisible();
  // No paging chrome: the readout is the total alone, and there is no pager.
  await expect(indexBar.getByRole("button"), "the index bar's only buttons are its fourteen letters").toHaveCount(14);
  // The screen readers' count is the filter's, from the first page on.
  await expect(grid).toHaveAttribute("aria-rowcount", String(PEOPLE + 1));
  // Idle moments read the rest without a scroll: 320 people are four pages of 100.
  await expect.poll(() => new Set(cursors).size, { timeout: 30_000 }).toBe(3);
  await expectStable(admin, "people list after idle read-ahead");
  await fillsHeight(admin, "1440");
  await numbersWhole(admin, "1440");

  // Scrolled to the end, the last person is there at once: nothing more to wait for.
  await grid.evaluate(el => { el.scrollTop = el.scrollHeight; });
  await expect(grid.getByRole("rowheader", { name: `D-0${PEOPLE}`, exact: true })).toBeVisible();
  await expect(grid.getByRole("row").last()).toHaveAttribute("aria-rowindex", String(PEOPLE + 1));
  expect(await grid.getByRole("row").count(), "rows in the DOM stay virtualized").toBeLessThan(80);

  for (const [width, height] of [[1440, 900], [1280, 800]] as const) {
    await admin.setViewportSize({ width, height });
    await forgetResize(admin);
    await grid.evaluate(el => { el.scrollTop = 0; });
    await fillsHeight(admin, `${width}`);
    // A ticked row brings the selection bar; the list still reaches the foot.
    const box = grid.getByRole("row").nth(1).locator("label", { has: admin.getByRole("checkbox") });
    await box.click();
    await expect(admin.getByRole("button", { name: t("uiLongTable.selection.clear"), exact: true })).toBeVisible();
    await fillsHeight(admin, `${width} with the selection bar`);
    await admin.getByRole("button", { name: t("uiLongTable.selection.clear"), exact: true }).click();
    // The record pane open narrows the list: the numbers stay whole.
    const panel = admin.getByRole("complementary", { name: t("people.panel"), exact: true });
    const gridWidth = () => grid.evaluate(el => el.clientWidth);
    const fullWidth = await gridWidth();
    await grid.getByRole("rowheader").first().click();
    await expect(panel).toBeVisible();
    await expect.poll(gridWidth).toBeLessThan(fullWidth);
    await numbersWhole(admin, `${width} with the record open`);
    await fillsHeight(admin, `${width} with the record open`);
    await admin.keyboard.press("Escape");
    await expect(panel).toBeHidden();
    await expect.poll(gridWidth).toBe(fullWidth);
    await expectStable(admin, `people list after resizing to ${width}`);
    await test.info().attach(`people-${width}`, { body: await admin.screenshot(), contentType: "image/png" });
  }

  // A registration's receipt stays docked at the foot with its undo: it floats over the list, which still fills the window.
  await registerEmployee(admin, { name: "Receipt Kept", unit: SETUP_DEPARTMENT });
  await admin.setViewportSize({ width: 1440, height: 900 });
  await go(admin, "/people");
  await expect(admin.locator("[data-status-dock]")).toContainText("Receipt Kept");
  await fillsHeight(admin, "1440 with a receipt docked", "foot");
  // The list's foot rises above the floating dock: its summary line and the rail's reset stay uncovered.
  const covered = await admin.evaluate(() => {
    const dock = document.querySelector("[data-status-dock] > *")!.getBoundingClientRect();
    const overlaps = (r: DOMRect) => r.width > 0 && r.left < dock.right && r.right > dock.left && r.top < dock.bottom && r.bottom > dock.top;
    const main = document.querySelector("#main")!;
    const feet = [...main.querySelectorAll('[data-pattern="list-record"] footer > *, [data-pattern="list-record"] nav button')];
    return feet.filter(el => overlaps(el.getBoundingClientRect())).map(el => el.textContent?.trim().slice(0, 40));
  });
  expect(covered, "controls and summary under the dock").toEqual([]);
  await admin.context().close();
});

// Six Hangul syllables, the widest common Korean name; built from code points so the source stays English.
const SIX_SYLLABLES = String.fromCodePoint(...[0, 1, 2, 3, 4, 5].map(i => 0xac00 + i * 1764));

test("people columns hold their content: a six-syllable name stays whole, the placement takes the rest, and title and position kind each read their own", { tag: "@hr" }, async ({ browser }) => {
  test.setTimeout(300_000);
  // Synthetic: a long workplace and department, so the workplace › department path is wider than any room left for it.
  const workplace = "Gyeonggi South Integrated Logistics Center Site Two";
  const department = "Quality Assurance and Customer Experience Team";
  const { admin } = await tenantInSetup(browser, "rosterfit", "Roster Fit Inc", false, workplace);
  await go(admin, "/org");
  await addDepartments(admin, workplace, [department]);
  await registerEmployee(admin, { name: SIX_SYLLABLES, number: "FIT-0001", unit: department, position: "Principal" });
  const fitRecord = new URL(admin.url()).pathname;
  const role = t("lifecycle.appoint.role");
  await hrAct(admin, t("lifecycle.menu.appoint"));
  const appoint = sheet(admin, new RegExp(t("lifecycle.title.APPOINT")));
  await appoint.getByRole("button", { name: t("lifecycle.appoint.add", { what: role }) }).click();
  await appoint.getByRole("textbox", { name: t("lifecycle.appoint.addLabel", { what: role }) }).fill("Team Lead");
  await appoint.getByRole("button", { name: t("lifecycle.appoint.addCommit"), exact: true }).click();
  await expect(appoint.getByRole("radio", { name: "Team Lead", exact: true })).toBeChecked();
  await todayPreset(appoint).click();
  await appoint.getByRole("button", { name: commitLabel({ kind: "APPOINT", mode: "apply", count: 1 }) }).click();
  await expect(appoint).toBeHidden();
  await registerEmployee(admin, { name: "Kim Gana", number: "FIT-0002", unit: department, position: "Associate" });
  // Two imported people with no employment type recorded, for the empty cells' look.
  await importPeople(admin, 2);

  const grid = admin.getByRole("grid", { name: t("people.table"), exact: true });
  const cellUnder = async (number: string, header: string) => {
    const column = await grid.getByRole("columnheader", { name: header, exact: true }).getAttribute("aria-colindex");
    return grid.getByRole("row").filter({ has: admin.getByRole("rowheader", { name: number, exact: true }) }).locator(`[aria-colindex="${column}"]`);
  };
  for (const [width, height] of [[1440, 900], [1280, 800]] as const) {
    await admin.setViewportSize({ width, height });
    await forgetResize(admin);
    await go(admin, "/people");
    await expect(grid.getByRole("rowheader", { name: "FIT-0002", exact: true })).toBeVisible();
    // Each title in its own column: the position kind never slides under the title, and none shows where none is recorded.
    await expect(await cellUnder("FIT-0001", t("enum.jobTitleKind.TITLE"))).toHaveText("Principal");
    await expect(await cellUnder("FIT-0001", t("enum.jobTitleKind.POSITION"))).toHaveText("Team Lead");
    await expect(await cellUnder("FIT-0002", t("enum.jobTitleKind.TITLE"))).toHaveText("Associate");
    await expect(await cellUnder("FIT-0002", t("enum.jobTitleKind.POSITION"))).toHaveText("");
    const layout = await grid.evaluate((el, place) => {
      const heads = [...el.querySelectorAll<HTMLElement>('[role="columnheader"]')];
      const unit = heads.find(h => h.textContent?.trim() === place)!;
      const names = [...el.querySelectorAll<HTMLElement>('[role="rowheader"] bdi')].filter(b => !b.classList.contains("code"));
      const cut = (b: HTMLElement) => b.scrollWidth > b.clientWidth + 1 || b.closest<HTMLElement>('[role="rowheader"]')!.scrollWidth > b.closest<HTMLElement>('[role="rowheader"]')!.clientWidth + 1;
      return {
        names: names.map(b => b.textContent),
        clipped: names.filter(cut).map(b => b.textContent),
        unit: unit.getBoundingClientRect().width,
        widest: Math.max(...heads.filter(h => h !== unit).map(h => h.getBoundingClientRect().width)),
        // Room left over after the last column: none, as the placement takes it.
        spare: el.getBoundingClientRect().right - heads.at(-1)!.getBoundingClientRect().right,
      };
    }, t("roster.col.place"));
    expect(layout.names, `${width}: names drawn`).toContain(SIX_SYLLABLES);
    expect(layout.clipped, `${width}: clipped names`).toEqual([]);
    expect(layout.unit, `${width}: the placement is the widest column`).toBeGreaterThan(layout.widest);
    expect(layout.spare, `${width}: blank band after the last column`).toBeLessThanOrEqual(20);
    // A missing employment type is muted text like an empty cell, not the link and accent colour.
    const tones = await admin.evaluate((missingText) => {
      const probe = (cls: string) => { const el = document.body.appendChild(document.createElement("span")); el.className = cls; const c = getComputedStyle(el).color; el.remove(); return c; };
      const missing = [...document.querySelectorAll('[role="grid"] [role="gridcell"] bdi')].find(b => b.textContent === missingText);
      const link = document.querySelector('[data-pattern="list-record"] footer a');
      return { missing: missing ? getComputedStyle(missing).color : null, muted: probe("muted"), link: link ? getComputedStyle(link).color : null };
    }, t("roster.type.missing"));
    test.info().annotations.push({ type: "tones", description: `${width}: ${JSON.stringify(tones)}` });
    expect(tones.missing, `${width}: missing type colour`).toBe(tones.muted);
    await test.info().attach(`people-fit-${width}`, { body: await admin.screenshot(), contentType: "image/png" });
    // Scoped to one workplace, every row is one entity's: its column gives way to the placement.
    await expect(grid.getByRole("columnheader", { name: t("roster.col.entity"), exact: true })).toBeVisible();
    await admin.getByRole("checkbox", { name: new RegExp(workplace) }).first().check();
    await expect(grid.getByRole("columnheader", { name: t("roster.col.entity"), exact: true })).toHaveCount(0);
    await expect(grid.getByRole("rowheader", { name: "FIT-0001", exact: true })).toBeVisible();
    await test.info().attach(`people-fit-scoped-${width}`, { body: await admin.screenshot(), contentType: "image/png" });
    // The record open beside the list: the name stays whole, and at 1440 every column still fits beside it.
    await grid.getByRole("rowheader", { name: "FIT-0001", exact: true }).click();
    await expect(admin.getByRole("complementary", { name: t("people.panel"), exact: true })).toBeVisible();
    const beside = await grid.evaluate((el, name) => {
      const cell = [...el.querySelectorAll<HTMLElement>('[role="rowheader"] bdi')].find(b => b.textContent === name)!;
      const heads = [...el.querySelectorAll<HTMLElement>('[role="columnheader"]')];
      return { clipped: cell.scrollWidth > cell.clientWidth + 1, over: heads.at(-1)!.getBoundingClientRect().right - el.getBoundingClientRect().right };
    }, SIX_SYLLABLES);
    expect(beside.clipped, `${width}: the name beside the record`).toBe(false);
    if (width === 1440) expect(beside.over, "1440: columns beside the record").toBeLessThanOrEqual(1);
    await test.info().attach(`people-fit-record-${width}`, { body: await admin.screenshot(), contentType: "image/png" });
    await admin.keyboard.press("Escape");
  }
  await expectStable(admin, "people columns");

  // The printed record gives the title and the position kind a row each (no grade recorded: its row is blank).
  await go(admin, fitRecord);
  await expect(admin.getByRole("heading", { level: 1, name: new RegExp(SIX_SYLLABLES) })).toBeVisible();
  await admin.getByRole("group", { name: t("empCard.verbs") }).getByRole("button", { name: t("empCard.verb.print") }).click();
  const paper = admin.getByRole("article", { name: t("empDoc.print.preview") });
  await expect(paper).toContainText("FIT-0001");
  const printed = (label: string) => paper.locator("th", { hasText: new RegExp(`^${label}$`) }).locator("xpath=following-sibling::td[1]");
  await expect(printed(t("enum.jobTitleKind.TITLE"))).toHaveText("Principal");
  await expect(printed(t("enum.jobTitleKind.POSITION"))).toHaveText("Team Lead");
  await expect(printed(t("enum.jobTitleKind.GRADE"))).toHaveText("—");
  await test.info().attach("people-fit-print-1280", { body: await paper.screenshot(), contentType: "image/png" });
  await admin.getByRole("button", { name: t("empDoc.print.close") }).click();
  await admin.context().close();
});

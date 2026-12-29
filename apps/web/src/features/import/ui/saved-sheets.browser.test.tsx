// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { expect as browserExpect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { mountBrowserModule, scanWcag22Matrix, type MountedGallery } from "../../../lib/gallery-browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./saved-sheets.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let mounted: MountedGallery;

// In Console, on a phone. A sheet all of whose columns are given is confirmed, another one waits as before.
beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "import-saved-sheets-test",
    readySelector: "#import-sheets-saved",
    viewport: { width: 390, height: 844 },
    moduleCode: `import ${JSON.stringify(fixture)};`,
  });
}, 60_000);

beforeEach(async () => {
  await mounted.page.reload();
  await browserExpect(mounted.page.locator("#import-sheets-saved")).toBeVisible();
});

afterAll(async () => {
  await mounted?.close();
});

const button = (name: string) => mounted.page.getByRole("button", { name, exact: true });
const item = (name: string) => mounted.page.locator("#import-sheets-saved > li").filter({ hasText: new RegExp(`^${name} · `) });
const says = (name: string, count: number, names?: string) =>
  browserExpect(item(name)).toContainText(`${t("importSheet.confirmSaved.item", { name, count })}${names ? ` · ${t("importSheet.leftOut", { names })}` : ""}`);
const field = (sheet: string, column: string, label: string) => mounted.page.getByRole("combobox", { name: t("importSheet.map.target", { sheet, column, label }), exact: true });
const take = (sheet: string, label: string, target: string) => item(sheet).getByRole("checkbox", { name: t("importSheet.leftOut.takeAs", { label, field: t(`import.target.${target}` as "import.target.phone") }) });
const confirm = (count: number) => button(t("importSheet.confirmSaved", { count }));
const more = (count: number) => button(t("importSheet.leftOut.moreOf", { count, sheet: "Staff" }));
const sent = () => mounted.page.evaluate(() => (window as unknown as { sent: unknown[] }).sent);

test("the one click names what it leaves out, and a heading of a known field is taken there in one press", async () => {
  await says("Staff", 1, "Mobile, Licence 1, Licence 2, Locker");
  await says("Site", 1, "Phone, Locker");
  await browserExpect(mounted.page.locator("#import-sheets-saved > li")).toHaveCount(2);
  expect(await mounted.page.locator("main").evaluate(el => el.scrollWidth - el.clientWidth)).toBe(0);
  await take("Staff", "Mobile", "phone").check();
  await take("Staff", "Licence 1", "qualifications").check();
  // The field takes several columns, so the second is still offered.
  await browserExpect(take("Staff", "Licence 2", "qualifications")).not.toBeChecked();
  await says("Staff", 3, "Licence 2, Locker, Size, Bus");
  await browserExpect(field("Staff", "B", "Mobile")).toHaveValue("phone");
  await take("Staff", "Licence 1", "qualifications").uncheck();
  await browserExpect(field("Staff", "E", "Licence 1")).toHaveValue("");
  await confirm(2).click();
  expect(await sent()).toEqual([{
    Staff: { header_row: 1, columns: { A: "name", B: "phone", C: null, D: null, E: null, F: null, G: null, H: null } },
    Site: { header_row: 1, columns: { A: "name", B: null, C: null } },
  }]);
}, 60_000);

test("what is chosen in a sheet's columns stands beside the button and is what it sends, whichever sheet is open", async () => {
  await take("Staff", "Mobile", "phone").check();
  await field("Staff", "B", "Mobile").selectOption("");
  await browserExpect(take("Staff", "Mobile", "phone")).not.toBeChecked();
  await field("Staff", "B", "Mobile").selectOption("phone");
  await browserExpect(take("Staff", "Mobile", "phone")).toBeChecked();
  await field("Staff", "D", "Size").selectOption("job");
  await says("Staff", 3, "Licence 1, Licence 2, Locker, Bus");

  // Another sheet's columns are opened and changed; both keep what was chosen.
  await button(t("importSheet.map", { name: "Site" })).click();
  await browserExpect(field("Staff", "D", "Size")).toHaveCount(0);
  await field("Site", "B", "Phone").selectOption("phone");
  await says("Site", 2, "Locker");
  await browserExpect(take("Site", "Phone", "phone")).toBeChecked();
  await button(t("importSheet.map", { name: "Staff" })).click();
  await browserExpect(field("Staff", "D", "Size")).toHaveValue("job");
  await confirm(2).click();
  expect(await sent()).toEqual([{
    Staff: { header_row: 1, columns: { A: "name", B: "phone", C: null, D: "job", E: null, F: null, G: null, H: null } },
    Site: { header_row: 1, columns: { A: "name", B: "phone", C: null } },
  }]);
}, 60_000);

test("a sheet saved alone sends nothing of the others and takes nothing from them", async () => {
  const { page } = mounted;
  await take("Staff", "Mobile", "phone").check();
  await button(t("importSheet.map", { name: "Site" })).click();
  await field("Site", "B", "Phone").selectOption("phone");
  // Refused: what was chosen stays.
  await page.evaluate(() => Object.assign(window, { refuse: true }));
  await button(t("importSheet.map.save", { name: "Site" })).click();
  await browserExpect(field("Site", "B", "Phone")).toHaveValue("phone");
  await page.evaluate(() => Object.assign(window, { refuse: false }));
  await button(t("importSheet.map.save", { name: "Site" })).click();

  const site = { header_row: 1, columns: { A: "name", B: "phone", C: null } };
  await browserExpect(item("Site")).toHaveCount(0);
  await browserExpect(page.getByRole("heading", { name: t("importSheet.sheet", { name: "Site" }) })).toBeFocused();
  expect(await sent()).toEqual([{ Site: site }, { Site: site }]);
  // The first sheet that waits is open, with its choice and every column, the one without a heading too.
  await browserExpect(take("Staff", "Mobile", "phone")).toBeChecked();
  await browserExpect(field("Staff", "B", "Mobile")).toHaveValue("phone");
  await browserExpect(field("Staff", "H", "")).toBeVisible();
  await confirm(1).click();
  expect(((await sent()) as { Staff: { columns: unknown } }[])[2]!.Staff.columns).toEqual({ A: "name", B: "phone", C: null, D: null, E: null, F: null, G: null, H: null });
}, 60_000);

test("a sheet that cannot be sent as it stands says why in its place, and the others can still be confirmed", async () => {
  const { page } = mounted;
  await take("Staff", "Mobile", "phone").check();
  await field("Staff", "D", "Size").selectOption("phone");
  const twice = `${t("importSheet.map.problem.duplicate", { field: t("import.target.phone"), count: 2 })}: Mobile, Size`;
  await browserExpect(item("Staff")).toContainText(`Staff · ${twice}`);
  await browserExpect(item("Staff").locator('[data-tone="warn"] > svg')).toBeVisible();
  await confirm(1).click();
  await browserExpect(item("Site")).toHaveCount(0);
  await browserExpect(item("Staff")).toContainText(twice);
  // What is held back until it can be sent keeps its answers and stays open.
  await browserExpect(field("Staff", "D", "Size")).toHaveValue("phone");
  await browserExpect(confirm(1)).toHaveCount(0);
  // Each name leads to its column, also when another sheet's columns are open.
  await button(t("importSheet.map", { name: "New" })).click();
  await item("Staff").getByRole("button", { name: "Size", exact: true }).click();
  await browserExpect(field("Staff", "D", "Size")).toBeFocused();
  await browserExpect(page.getByRole("region", { name: t("importSheet.sheet", { name: "Staff" }), exact: true })).toContainText(twice);
  await field("Staff", "A", "Name").selectOption("");
  await button(t("importSheet.map.problem.name")).click();
  await browserExpect(page.getByRole("heading", { name: t("importSheet.sheet", { name: "Staff" }) })).toBeFocused();
  await field("Staff", "A", "Name").selectOption("name");
  await field("Staff", "D", "Size").selectOption("");
  await browserExpect(confirm(1)).toBeVisible();
  await mounted.page.getByRole("checkbox", { name: t("importSheet.map.skip", { name: "Staff" }) }).check();
  await browserExpect(item("Staff")).toHaveText(`Staff · ${t("importSheet.status.skipped")}`);
  // Nothing is left to confirm beside it.
  await browserExpect(confirm(1)).toHaveCount(0);
  await button(t("importSheet.map.save", { name: "Staff" })).click();
  // What was sent is done with: the sheet stands as it was read, and is read anew from there.
  await button(t("importSheet.remap", { name: "Staff" })).click();
  await mounted.page.getByRole("checkbox", { name: t("importSheet.map.skip", { name: "Staff" }) }).uncheck();
  await button(t("importSheet.map.save", { name: "Staff" })).click();
  expect(await sent()).toMatchObject([{ Site: { columns: { B: null } } }, { Staff: { skip: true } }, { Staff: { skip: false } }]);
  await browserExpect(take("Staff", "Mobile", "phone")).not.toBeChecked();
}, 60_000);

test("the count of the rest opens the sheet's columns", async () => {
  await button(t("importSheet.map", { name: "New" })).click();
  await browserExpect(field("Staff", "B", "Mobile")).toHaveCount(0);
  await more(2).click();
  await browserExpect(field("Staff", "B", "Mobile")).toBeVisible();
  await browserExpect(mounted.page.getByRole("heading", { name: t("importSheet.sheet", { name: "Staff" }) })).toBeFocused();
}, 60_000);

test("while the file is read the pressed button says so in its own place, and nothing moves or can be answered", async () => {
  const { page } = mounted;
  const places = () => page.evaluate(() => [...document.querySelectorAll("main *")].map((el) => el.getBoundingClientRect()).map(({ x, y, width, height }) => [x, y, width, height].map(Math.round).join()));
  await page.evaluate(() => Object.assign(window, { hold: true }));
  for (const width of [390, 1280]) {
    await page.setViewportSize({ width, height: 844 });
    for (const pressed of [confirm(2), button(t("importSheet.map.save", { name: "Staff" }))]) {
      await pressed.scrollIntoViewIfNeeded();
      const [before, box] = [await places(), (await pressed.boundingBox())!];
      await pressed.click();
      const reading = page.getByRole("button", { name: t("importSheet.reading") });
      await browserExpect(reading).toBeFocused();
      const now = (await reading.boundingBox())!;
      expect([now.x, now.y, now.width, now.height]).toEqual([box.x, box.y, box.width, box.height]);
      const after = await places();
      expect(before.filter((x) => !after.includes(x))).toEqual([]);
      for (const box of await page.locator("main").locator("input, select").all()) await browserExpect(box).toBeDisabled();
      // Refused: all is as before.
      await page.evaluate(() => (window as unknown as { fail: () => void }).fail());
      await browserExpect(pressed).toBeFocused();
      expect(await places()).toEqual(before);
    }
  }
}, 60_000);

test("a reading that no answer asked for moves nothing", async () => {
  const heading = mounted.page.getByRole("heading", { name: t("importSheet.sheet", { name: "Staff" }) });
  await button(t("importSheet.map.save", { name: "Staff" })).click();
  await browserExpect(heading).toBeFocused();
  const focused = await mounted.page.evaluate(async () => {
    (document.activeElement as HTMLElement).blur();
    (window as unknown as { again: () => void }).again();
    for (let i = 0; i < 20; i++) await new Promise((next) => requestAnimationFrame(next));
    return document.activeElement?.tagName;
  });
  expect(focused).toBe("BODY");
}, 60_000);

test("the list reads in both themes, on a phone and a desktop", async () => {
  await field("Staff", "D", "Size").selectOption("name");
  await browserExpect(item("Staff").locator('[data-tone="warn"]')).toBeVisible();
  expect(await scanWcag22Matrix(mounted.page)).toEqual([]);
}, 60_000);

test("whatever is answered, in whatever order the readings come, the list, the columns and the click say the same", async () => {
  const { wrong, checks } = await mounted.page.evaluate(async () => {
    const { machine, checks } = window as unknown as { machine: (seed: number, steps: number) => Promise<string | null>; checks: Record<string, number> };
    const wrong: (string | null)[] = [];
    for (let i = 0; i < 200 && wrong.length < 3; i++) wrong.push(...[await machine(i * 7_919 + 1, 40)].filter(Boolean));
    return { wrong, checks };
  });
  expect(wrong).toEqual([]);
  // The rows were checked as read, after a reading of their own, not at all where that asked something, and where a sheet could not be sent.
  expect(Object.values(checks).every((n) => n > 5), JSON.stringify(checks)).toBe(true);
}, 60_000);

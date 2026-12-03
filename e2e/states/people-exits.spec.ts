// SPDX-License-Identifier: LicenseRef-Proprietary
import { installFaultClock } from "./fault-clock";
import { mockNavigate } from "../mock/navigation";
import { loadCatalog, t } from "@console/i18n";
import { expect, test, type Locator, type Page } from "@playwright/test";
import { expectAxe, fits } from "../a11y";
import { exitTrail, mockExitCase } from "../mock/people-exits";
import { peopleExitScreens, type ExitCaseState } from "./people-exits";
import { mockScreen } from "../mock/screen";
import { screens } from "./registry";
import { mockRoute } from "../mock/route";
import { guardRawIds } from "../raw-id-guard";
import { EXIT_LEGS } from "../../apps/web/src/features/people/domain/exit-legs";
import { expectClassic, experienceState } from "../experience";

const exitCaseScreen = peopleExitScreens[0];
/** A leg of the board: a named region in Classic, a ledger row headed by the leg's name in Console. */
const leg = (page: Page, board: Locator, key: typeof EXIT_LEGS[number]) => {
  const name = t(`exit.board.leg.${key}`);
  return board.getByRole("region", { name, exact: true }).or(board.getByRole("row").filter({ has: page.getByRole("rowheader", { name }) }));
};

test.beforeAll(() => loadCatalog("ko"));

for (const state of Object.keys(exitCaseScreen.states) as ExitCaseState[]) for (const width of [1440, 1200, 390]) {
  test(`exit-case ${state} at ${width}px @ui-state`, async ({ page }) => {
    await page.setViewportSize({ width, height: 1000 });
    const fixture = await mockScreen(page, screens[1], "populated");
    if (state === "failed") await installFaultClock(page);
    await mockExitCase(page, state);
    try {
      await page.goto(exitCaseScreen.path);
      const main = page.getByRole("main");
      if (state === "missing") await expect(main.getByRole("heading", { name: t("common.read.notFound.title") })).toBeVisible();
      else if (state === "failed") await expect(main.getByRole("button", { name: t("common.retry"), exact: true })).toBeVisible();
      else {
        const board = main.getByRole("region", { name: t("exit.board.board"), exact: true });
        await expect(board).toBeVisible();
        const legs = EXIT_LEGS.map(key => leg(page, board, key));
        for (const leg of legs) await expect(leg).toBeVisible();
        await expect(main.getByRole("region", { name: "사건 일정", exact: true }).getByText("오늘", { exact: true })).toBeVisible();
        await expect(legs[2]!).toContainText("D-3");
        await expect(legs[2]!.getByText("급여 연동 전", { exact: true })).toHaveCount(3);
        await expect(legs[2]!).not.toContainText("D+9");
        await expect(board).not.toContainText("2099");
        for (const item of exitTrail().items.filter(item => item.kind !== "FIL")) await expect(board).toContainText(item.label);
        if (state === "closed") await expect(board.getByRole("button")).toHaveCount(0);
        else await expect(legs[2]!.getByRole("button", { name: "증빙 확인 완료", exact: true })).toHaveCount(4);
      }
      await fits(page, `exit-case/${state}/${width}`);
      await expectAxe(page, `exit-case/${state}/${width}`);
      expect(fixture.unexpected).toEqual([]);
    } finally { await page.close(); fixture.release(); }
  });
}

// Where the legs sit is the style's. Classic sets them side by side and wraps them as the page narrows. Console lists
// them as the rows of one ledger; no board draws the exit case, so that is the render's value, and at 390 it owes only
// the invariants.
for (const experience of ["baseline", "console"] as const) test.describe(() => {
  test.use({ storageState: experienceState(experience) });
  for (const state of Object.keys(exitCaseScreen.states).filter(state => state !== "missing" && state !== "failed") as ExitCaseState[]) for (const width of experience === "baseline" ? [1440, 1200, 390] : [1440, 1200]) {
    test(`exit-case ${state} legs ${experience === "baseline" ? "sit side by side and wrap" : "stack as ledger rows"} at ${width}px in ${experience} @ui-state${experience === "baseline" ? " @baseline" : ""}`, async ({ page }) => {
      await page.setViewportSize({ width, height: 1000 });
      const fixture = await mockScreen(page, screens[1], "populated");
      await mockExitCase(page, state);
      try {
        await page.goto(exitCaseScreen.path);
        if (experience === "baseline") await expectClassic(page);
        const board = page.getByRole("main").getByRole("region", { name: t("exit.board.board"), exact: true });
        const legs = EXIT_LEGS.map(key => leg(page, board, key));
        for (const leg of legs) await expect(leg).toBeVisible();
        const boxes = (await Promise.all(legs.map(leg => leg.boundingBox()))).map(box => box!);
        if (experience === "console") for (let i = 1; i < boxes.length; i++) expect(boxes[i]!.y).toBeGreaterThanOrEqual(boxes[i - 1]!.y + boxes[i - 1]!.height - 1);
        else if (width >= 1360) expect(new Set(boxes.map(box => box.y)).size).toBe(1);
        else if (width === 1200) expect(boxes[3]!.y).toBeGreaterThan(boxes[0]!.y);
        else for (let i = 1; i < boxes.length; i++) expect(boxes[i]!.y).toBeGreaterThanOrEqual(boxes[i - 1]!.y + boxes[i - 1]!.height);
        expect(fixture.unexpected).toEqual([]);
      } finally { await page.close(); fixture.release(); }
    });
  }
});

test("exit board is discoverable in /_gallery @ui-state", async ({ page }) => {
  const fixture = await mockScreen(page, screens[1], "populated");
  try {
    await mockNavigate(page, "/_gallery");
    await expect(page.locator("#gallery-exit-board").getByRole("region", { name: "단계별 업무", exact: true })).toBeVisible();
  } finally { await page.close(); fixture.release(); }
});

test("P1-1 each leg exposes its cards as a list @ui-state", async ({ page }) => {
  const fixture = await mockScreen(page, screens[1], "populated");
  await mockExitCase(page, "reported");
  try {
    await page.goto(exitCaseScreen.path);
    await expect(page.getByRole("region", { name: "퇴직" })).toHaveCount(1);
    const action = page.locator("#exit-now");
    await expect(action).toBeVisible();
    const ribbon = page.getByRole("region", { name: "사건 일정", exact: true });
    expect((await action.boundingBox())!.y).toBeLessThan((await ribbon.boundingBox())!.y);
    for (const item of exitTrail().items) {
      await expect(page.getByRole("listitem").and(page.locator(`[id="item-${item.id}"]`))).toBeVisible();
    }
  } finally { await page.close(); fixture.release(); }
});

test("P1-2 blocking payroll documents keep their legal date and completion path @ui-state", async ({ page }) => {
  const fixture = await mockScreen(page, screens[1], "populated");
  await mockExitCase(page, "reported");
  try {
    await page.goto(exitCaseScreen.path);
    for (const key of ["X8", "X14", "X15"]) {
      const item = exitTrail().items.find(item => item.item_key === key)!;
      const card = page.locator(`[id="item-${item.id}"]`);
      await expect(card.locator('time[datetime="2026-11-09"]')).toBeVisible();
      await expect(card.getByRole("button", { name: "증빙 확인 완료", exact: true })).toBeEnabled();
      await expect(card).not.toContainText("D+9");
    }
  } finally { await page.close(); fixture.release(); }
});

test("P1-3 header and countdown follow the tenant deadline window @ui-state", async ({ page }) => {
  const fixture = await mockScreen(page, screens[1], "populated");
  await mockExitCase(page, "reported");
  const settings = (days: number) => mockRoute(page, "get", "/api/v1/settings", { status: 200, json: { can_change: false, items: [{
    key: "display.deadline_due_soon_days", kind: { type: "int", unit: "days" }, default: days, value: days,
    looser_when: "neutral", governance: "read_only", legal_basis: null, version: "code_default", effective_from: null, scheduled: [],
    source: { layer: "code_default", scope_entity_id: null },
    chain: [
      { layer: "tenant", scope_entity_id: null, value: null, effective_from: null, deciding: false },
      { layer: "code_default", scope_entity_id: null, value: days, effective_from: null, deciding: true },
    ],
  }] } });
  try {
    for (const days of [2, 12]) {
      await settings(days);
      await page.goto(exitCaseScreen.path);
      const settlement = leg(page, page.getByRole("main"), "settlement");
      const chip = settlement.getByText("D-3", { exact: true });
      await expect(chip).toBeVisible();
      await expect(chip).toHaveClass(new RegExp(days === 2 ? "far" : "due"));
      await expect(settlement.getByText(t("exit.board.dueSoon"), { exact: true })).toHaveCount(days === 2 ? 0 : 1);
    }
  } finally { await page.close(); fixture.release(); }
});

for (const width of [1440, 390]) for (const theme of ["light", "dark"]) {
  test(`close refusal opens blocking item ${width} ${theme} @ui-state`, async ({ page }) => {
    await guardRawIds(page.context());
    await page.setViewportSize({ width, height: 1000 });
    await page.addInitScript(value => localStorage.setItem("console.theme", value), theme);
    const fixture = await mockScreen(page, screens[1], "populated");
    await mockExitCase(page, "reported");
    const problem: import("@console/api").components["schemas"]["LifecycleProblem"] = {
      type: "about:blank", title: "Conflict", status: 409, error: { code: "lifecycle.refuse.close_blocked", message: "internal basis" },
    };
    await page.route(url => url.pathname === `/api/v1/lifecycle-cases/${exitTrail().id}/close`, route => route.fulfill({ status: 409, contentType: "application/problem+json", json: problem }));
    await page.goto(exitCaseScreen.path);
    await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
    await page.getByRole("button", { name: t("lifecycle.trail.close"), exact: true }).click();
    const refusal = page.getByRole("alert");
    const reason = t("lifecycle.refuse.close_blocked");
    expect(reason).not.toBe("lifecycle.refuse.close_blocked");
    await expect(refusal).toContainText(reason);
    await expect(refusal).not.toContainText("internal basis");
    await expect(refusal.locator('code[translate="no"]')).toHaveText("lifecycle.refuse.close_blocked");
    const diagnostic = refusal.locator('code[translate="no"]');
    await expect(diagnostic).toBeHidden();
    await refusal.locator("summary").focus();
    await page.keyboard.press("Enter");
    await expect(diagnostic).toBeVisible();
    await page.screenshot({ path: test.info().outputPath(`command-refusal-${width}-${theme}.png`), fullPage: true });
    await page.keyboard.press("Space");
    await expect(diagnostic).toBeHidden();
    const link = refusal.getByRole("link", { name: t("lifecycle.trail.openBlocking"), exact: true });
    await expect(link).toHaveAttribute("href", `${exitCaseScreen.path}#item-${exitTrail().items[0]!.id}`);
    await link.click();
    await expect(page).toHaveURL(new RegExp(`#item-${exitTrail().items[0]!.id}$`));
    await fits(page, `close-refusal/${width}/${theme}`);
    await expectAxe(page, `close-refusal/${width}/${theme}`);
    expect(fixture.unexpected).toEqual([]);
  });
}

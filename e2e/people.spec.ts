import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { expectAccessible, fits as fitsOn } from "./a11y";
import { forgetResize } from "./stability";
import { go, routeReady, gotoAndWait } from "./flows";
import { tenantWithExecutive } from "./setup-flows";
import { rosterXlsx } from "./workbook";
import { confirmImportColumns, chooseWorkbook, payPeriod } from "./helpers/import";
import { registerSheet } from "./helpers/register";
import { recordPane } from "./helpers/roster";
import { ko } from "../packages/i18n/src/catalogs/ko";

test.beforeAll(() => loadCatalog("ko"));

test("an HR admin imports a roster: preview → dry run → apply bound to it", { tag: "@hr" }, async ({ browser }) => {
  const { admin } = await tenantWithExecutive(browser, "peopleco", "사람주식회사");
  await test.step("a fresh navigation focuses the page heading", async () => {
    await gotoAndWait(admin, "/people");
    await expect(admin.getByRole("main").getByRole("heading", { level: 1 })).toBeFocused();
  });
  await test.step("navigation with focus left on the nav link focuses the page heading", async () => {
    await go(admin, "/org");
    const people = admin.getByRole("navigation", { name: "주 메뉴" }).getByRole("link", { name: t("shell.link.people"), exact: true });
    await people.focus();
    await expect(people).toBeFocused();
    await people.press("Enter");
    await routeReady(admin, "/people");
    await expect(admin.getByRole("main").getByRole("heading", { level: 1 })).toBeFocused();
  });
  await admin.getByRole("link", { name: "가져오기" }).first().click();

  await expect(admin.getByRole("heading", { name: "직원 명부 가져오기", level: 1 })).toBeVisible();
  await expectAccessible(admin, "import: upload");
  await chooseWorkbook(admin, "roster.xlsx", await rosterXlsx("사람주식회사", [
    ["E-001", "김하나", "인사팀", "과장", "2024-03-02"],
    ["E-002", "박둘", "영업팀", "대리", "2025-01-06"],
  ]));
  await payPeriod(admin);
  await admin.getByRole("button", { name: "명부 미리보기" }).click();
  await confirmImportColumns(admin);
  await expect(admin.locator('[aria-current="step"]')).toHaveText("열 확인");
  await expectAccessible(admin, "import: column review");
  await admin.getByRole("button", { name: "모의 반영 실행" }).click();
  await expect(admin.locator('[aria-current="step"]')).toHaveText("모의 반영");
  await expectAccessible(admin, "import: dry run");
  await admin.getByRole("button", { name: "명부 반영: 신규 2명 · 갱신 0명" }).click();
  await expect(admin.getByRole("heading", { name: "반영했습니다" })).toBeVisible();
  await expectAccessible(admin, "import: applied");

  await admin.getByRole("link", { name: "직원 보기" }).click();
  await expect(admin.getByRole("rowheader", { name: "김하나", exact: true })).toBeVisible();
  await admin.getByRole("rowheader", { name: "김하나", exact: true }).click();
  const peek = recordPane(admin);
  await expect(peek).toContainText("E-001");
  // Trunk's panel rows stay in the peek (regression: the peek dropped them once): the job under 기본, the pay under 급여.
  await expect(peek.getByRole("term").filter({ hasText: /^직위$/ })).toBeVisible();
  await expectAccessible(admin, "people list + detail panel");
  await peek.getByRole("tab", { name: "급여", exact: true }).click();
  await expect(peek.getByRole("term").filter({ hasText: "기본급" })).toBeVisible();

  const row = admin.getByRole("grid", { name: "직원", exact: true }).getByRole("row").filter({ has: admin.getByRole("rowheader", { name: "김하나", exact: true }) });
  const focusSettled = async () => {
    await routeReady(admin, "/people");
    // Let the route's three-frame heading restore finish before asserting who kept focus.
    await admin.evaluate(() => new Promise<void>(resolve => requestAnimationFrame(() => requestAnimationFrame(() => requestAnimationFrame(() => resolve())))));
  };
  await test.step("Escape from the panel returns focus to its roster row", async () => {
    const openRecord = peek.getByRole("button", { name: ko["uiFlexibleColumns.openInTab"], exact: true });
    await openRecord.focus();
    await expect(openRecord).toBeFocused();
    await admin.keyboard.press("Escape");
    await expect(peek).toBeHidden();
    await focusSettled();
    await expect(row).toBeFocused();
  });
  await test.step("Back from the record returns focus to its roster row", async () => {
    await row.press("o");
    await expect(admin.getByRole("heading", { level: 1 })).toContainText("김하나");
    await admin.goBack();
    await focusSettled();
    await expect(row).toBeFocused();
  });

  // Phone width: the bottom bar carries the main menu in the desk's order, its last place discloses the rest, and no
  // screen scrolls sideways. 구성원 and 조직 follow 할 일 in the bar; 설정 comes later in the menu, behind the last place.
  await admin.setViewportSize({ width: 390, height: 844 });
  await forgetResize(admin);
  const fits = (screen: string) => fitsOn(admin, screen);
  await go(admin, "/");
  const nav = admin.getByRole("navigation", { name: t("shell.nav"), exact: true });
  const people = nav.getByRole("link", { name: t("shell.link.people"), exact: true });
  const settings = nav.getByRole("link", { name: t("shell.link.settings"), exact: true });
  await expect(nav.getByRole("link", { name: t("shell.link.todo") })).toBeVisible();
  await expect(people).toBeVisible();
  await expect(settings).toBeHidden();
  const menu = nav.getByRole("button", { name: t("shell.nav.more"), exact: true });
  await menu.click();
  await expect(menu).toHaveAttribute("aria-expanded", "true");
  // Opening it moves focus to the first place it discloses.
  await expect(nav.getByRole("listitem").filter({ has: admin.getByRole("button", { name: t("shell.nav.more"), exact: true }) }).getByRole("link").first()).toBeFocused();
  await admin.keyboard.press("Escape");
  await expect(menu).toBeFocused();
  await expect(settings).toBeHidden();
  // A place it discloses is reached through it, and the menu closes behind it.
  await menu.click();
  await settings.click();
  await expect(admin).toHaveURL(/\/settings/);
  await expect(settings).toBeHidden();
  await people.click();
  await expect(admin.getByRole("rowheader", { name: "김하나", exact: true })).toBeVisible();
  await expect(people).toHaveAttribute("aria-current", "page");
  await fits("people");
  await expectAccessible(admin, "people list at 390px");
  await nav.getByRole("link", { name: t("shell.link.org"), exact: true }).click();
  await expect(admin.getByRole("heading", { name: "조직 구조", level: 1 })).toBeVisible();
  await fits("org");
  await go(admin, "/people/new");
  await expect(registerSheet(admin)).toBeVisible();
  await fits("register employee (no unit yet)");
  await go(admin, "/people/import");
  await expect(admin.getByRole("button", { name: "파일 선택" })).toBeVisible();
  await fits("import");
});

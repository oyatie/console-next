// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Page, type TestInfo } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { expectAccessible, expectAxe, fits } from "./a11y";
import { go, registerEmployee, routeReady } from "./flows";
import { SETUP_DEPARTMENT, setupCompany, startOperations, tenantBeforeSetup } from "./setup-flows";
import { forgetResize } from "./stability";
import { openNav, setTheme } from "./shell";

test.beforeAll(() => loadCatalog("ko"));

const rail = (page: Page) => page.getByRole("navigation", { name: t("shell.nav"), exact: true });
/** Every module link, the ones that do not fit the bar included; the overflow closes after, as a user leaves it. */
async function expectTopLinks(page: Page, names: (string | RegExp)[]) {
  await expect((await openNav(page)).getByRole("link")).toHaveText(names);
  await page.keyboard.press("Escape");
}
/** The to-do link, its count in a badge beside its name. */
const todo = () => new RegExp(`^${t("shell.link.todo")}(?:\\d+\\+?)?$`);

async function captureRail(page: Page, info: TestInfo, phase: string) {
  for (const width of [1440, 390]) {
    await page.setViewportSize({ width, height: 900 });
    await forgetResize(page);
    for (const theme of ["light", "dark"] as const) {
      // The theme lives in the account menu, whose opening closes the module overflow: the nav opens after it.
      await setTheme(page, theme);
      await expectAccessible(page, `${phase} rail ${width} ${theme}`);
      // The overflow opens over the screen, so its scan covers the navigation alone.
      await openNav(page);
      await expectAxe(page, `${phase} modules ${width} ${theme}`, { include: `nav[aria-label="${t("shell.nav")}"]` });
      await fits(page, `${phase} rail ${width}`);
      await page.screenshot({ path: info.outputPath(`${phase}-${width}-${theme}.png`), fullPage: true });
      await page.keyboard.press("Escape");
    }
  }
  await page.setViewportSize({ width: 1440, height: 900 });
  await forgetResize(page);
}

test("the rail grows from setup facts and keeps module navigation flat", async ({ browser }, info) => {
  const { admin, exec } = await tenantBeforeSetup(browser, "navshell", "메뉴검증회사", false, "none");
  await go(admin, "/");
  // Setup opens what its unblocked steps fix: the roster import, the org, access, and the overtime rule's confirmation
  // under settings.
  // Attendance stands locked in its place, with why, until its module is ready.
  await expectTopLinks(admin, [todo(), t("shell.link.people"), t("shell.link.org"), t("shell.link.attendance"), t("shell.link.access"), t("shell.link.settings")]);
  await expect(rail(admin).getByRole("link", { name: t("shell.link.attendance"), exact: true })).toHaveAttribute("aria-disabled", "true");
  await go(exec, "/");
  await expectTopLinks(exec, [todo()]);
  await captureRail(admin, info, "setup");

  // Readiness still hides unusable modules when the checklist is refused.
  await admin.route("**/api/v1/onboarding/checklist", route => route.fulfill({ status: 403, json: { error: { code: "forbidden", message: "권한이 없습니다" } } }));
  await admin.reload();
  await routeReady(admin, "/");
  await expectTopLinks(admin, [todo(), t("shell.link.people"), t("shell.link.org"), t("shell.link.attendance"), t("shell.link.access")]);
  // If both reads fail, retain the last confirmed module readiness for this account.
  await admin.route("**/api/v1/onboarding/modules", route => route.fulfill({ status: 503, json: { error: { code: "unavailable" } } }));
  await admin.reload();
  await routeReady(admin, "/");
  await expectTopLinks(admin, [todo(), t("shell.link.people"), t("shell.link.org"), t("shell.link.attendance"), t("shell.link.access")]);
  await admin.unroute("**/api/v1/onboarding/checklist");
  await admin.unroute("**/api/v1/onboarding/modules");
  await admin.reload();
  await routeReady(admin, "/");
  await expectTopLinks(admin, [todo(), t("shell.link.people"), t("shell.link.org"), t("shell.link.attendance"), t("shell.link.access"), t("shell.link.settings")]);

  await setupCompany(admin, "메뉴검증회사");
  await go(admin, "/");
  await expectTopLinks(admin, [todo(), t("shell.link.people"), t("shell.link.org"), t("shell.link.attendance"), t("shell.link.access"), t("shell.link.settings")]);
  await go(admin, "/people");
  await registerEmployee(admin, { name: "메뉴직원", number: "NAV-001", unit: SETUP_DEPARTMENT });
  await startOperations(admin);
  // The notification center needs the tenant's enrollment in the notifications module as well as its toggle; a new tenant has none.
  await expectTopLinks(admin, [todo(), t("shell.link.people"), t("shell.link.org"), t("shell.link.attendance"), t("shell.link.payroll"), t("shell.link.approvals"), t("shell.link.statutory"), t("shell.link.appointments"), t("shell.link.certificates"), t("shell.link.settings")]);
  await go(admin, "/people");
  await expectAccessible(admin, "operating return to people");
  await captureRail(admin, info, "operating");

  await go(admin, "/org/entities");
  await expect(admin.getByRole("main").getByRole("link", { name: "법인·사업장", exact: true })).toHaveAttribute("aria-current", "page");
  await expect(rail(admin).getByRole("link", { name: t("shell.link.org"), exact: true })).toHaveAttribute("aria-current", "page");
  // Sections never become module links. The overflow is opened first: its folded links are hidden while it is closed.
  await openNav(admin);
  await expect(rail(admin).getByRole("link", { name: "법인·사업장", exact: true })).toHaveCount(0);
  await expect(rail(admin).getByRole("link", { name: "퇴직 진행", exact: true })).toHaveCount(0);
  await rail(admin).getByRole("link", { name: t("shell.link.people"), exact: true }).click();
  const exits = admin.getByRole("main").getByRole("navigation", { name: t("roster.head.title"), exact: true }).getByRole("link", { name: "퇴직 진행", exact: true });
  await exits.click();
  await expect(exits).toHaveAttribute("aria-current", "page");
  await expect(admin).toHaveURL(/\/people\?tab=exits$/);
  await expect(rail(admin).getByRole("link", { name: t("shell.link.people"), exact: true })).toHaveAttribute("aria-current", "page");
  await openNav(admin);
  await expect(rail(admin).getByRole("link", { name: "퇴직 진행", exact: true })).toHaveCount(0);
  await expect(rail(admin).locator("ul ul")).toHaveCount(0);
  await expect(rail(admin).getByRole("link", { name: "법인·사업장", exact: true })).toHaveCount(0);
  await rail(admin).getByRole("link", { name: t("shell.link.settings"), exact: true }).click();
  await admin.getByRole("main").getByRole("link", { name: "기간 잠금", exact: true }).click();
  await expect(rail(admin).getByRole("link", { name: t("shell.link.settings"), exact: true })).toHaveAttribute("aria-current", "page");
  // Of the rail's links: the rail also keeps a hidden copy of its items to measure what fits.
  await expect(rail(admin).getByRole("link").and(admin.locator('[aria-current="page"]'))).toHaveCount(1);
  await go(admin, "/requests");
  await expect(admin.getByRole("main").getByRole("heading", { level: 1 })).toHaveText("요청 결과");
  await expect((await openNav(admin)).getByRole("link", { name: "요청 결과", exact: true })).toHaveCount(0);

  await exec.reload();
  await go(exec, "/");
  await expectTopLinks(exec, [todo(), t("shell.link.approvals")]);
  await exec.getByRole("main").getByRole("link", { name: t("shell.link.requests"), exact: true }).click();
  await expect(exec).toHaveURL(/\/people\/requests$/);
  await expect(exec.getByRole("main").getByRole("heading", { level: 1 })).toBeVisible();
  await expectAccessible(exec, "requester navigation");
});

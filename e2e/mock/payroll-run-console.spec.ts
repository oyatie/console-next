// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtDateInput, fmtMonth, fmtNumber } from "@console/i18n/format";
import { EXPERIENCE_KEY } from "../../apps/web/src/lib/prefs";
import { commitLabel } from "../../apps/web/src/ui/composer/actions";
import { expectAxe, fits } from "../a11y";
import { test } from "../locale-fixture";
import { shot, withFullPage } from "../shots";
import { payrollScreens } from "../states/payroll";
import { failure, id, modules, screenAccess } from "./fixtures";
import { mockRoute } from "./route";
import {
  saeonAdminToken,
  saeonAdminUser,
  saeonOrgStructure,
  saeonPayGroups,
  saeonPayrollRates,
  saeonPayrollRunDetail,
  saeonUniverse,
} from "./saeon";
import { mockScreen } from "./screen";

test.beforeAll(() => loadCatalog("ko"));

async function enableConsoleExperience(page: Page, theme: "light" | "dark" = "light") {
  await page.addInitScript(
    ({ expKey, themeValue }) => {
      localStorage.setItem(expKey, "console");
      localStorage.setItem("console.theme", themeValue);
      localStorage.setItem("console.locale", "ko");
    },
    { expKey: EXPERIENCE_KEY, themeValue: theme },
  );
}

async function setupSaeonPayrollRun(page: Page, theme: "light" | "dark" = "light") {
  await enableConsoleExperience(page, theme);
  const fixture = await mockScreen(page, payrollScreens[0], "populated");
  const groups = saeonPayGroups();
  const initialDetail = saeonPayrollRunDetail({ offset: 0, limit: 50 });
  const runId = initialDetail.run.id;

  const payrollAccess = screenAccess(`/payroll/runs/${runId}`);
  const orgAccess = screenAccess("/org");
  const peopleAccess = screenAccess("/people");
  const approvalsAccess = screenAccess("/approvals");
  const attendanceAccess = screenAccess("/attendance");
  const statutoryAccess = screenAccess("/statutory");

  await mockRoute(page, "post", "/api/v1/auth/token/refresh", { status: 200, json: saeonAdminToken() });
  await mockRoute(page, "get", "/api/v1/users/me", { status: 200, json: saeonAdminUser() });
  await mockRoute(page, "get", "/api/v1/onboarding/modules", {
    status: 200,
    json: [...modules.ready, { key: "payroll", ready: true, unblock: null }],
  });
  await mockRoute(page, "get", "/api/v1/access/me", {
    status: 200,
    json: {
      ...payrollAccess,
      entries: [
        ...payrollAccess.entries,
        ...orgAccess.entries,
        ...peopleAccess.entries,
        ...approvalsAccess.entries,
        ...attendanceAccess.entries,
        ...statutoryAccess.entries,
      ],
    },
  });
  await mockRoute(page, "get", "/api/v1/payroll/pay-groups", { status: 200, json: groups });
  await mockRoute(page, "get", "/api/v1/payroll/reference/rates", {
    status: 200,
    json: saeonPayrollRates(),
  });
  await mockRoute(page, "get", "/api/v1/payroll/runs/{id}", request => {
    const query = new URL(request.url()).searchParams;
    const offset = Number(query.get("offset") ?? 0);
    const limit = Number(query.get("limit") ?? 50);
    const missing_bank_only = query.get("missing_bank_only") === "true";
    const attention_only = query.get("attention_only") === "true";
    const q = query.get("q") ?? undefined;
    return { status: 200, json: saeonPayrollRunDetail({ offset, limit, missing_bank_only, attention_only, q }) };
  });

  return { fixture, runId, initialDetail, groups };
}

// A phone's list of the run has no box to tick.
for (const width of [1440, 1280]) test(`ticking a person of the run moves no row (${width}px)`, async ({ page }) => {
  await page.setViewportSize({ width, height: 900 });
  const { runId } = await setupSaeonPayrollRun(page);
  await page.goto(`/payroll/runs/${runId}`);
  const rows = page.getByRole("grid", { name: t("payroll.run.registerLabel"), exact: true }).locator("tbody tr[data-id]");
  await expect(rows).toHaveCount(10);
  const places = () => rows.evaluateAll((all) => all.map((row) => row.getBoundingClientRect().top));
  const box = rows.nth(2).getByRole("checkbox"), before = await places();
  await box.locator("xpath=ancestor::label[1]").click();
  await expect(box).toBeChecked();
  expect(await places()).toEqual(before);
});

for (const width of [1440, 1280, 390]) {
  for (const theme of ["light", "dark"] as const) {
    test(`Console /payroll/runs/$id renders P6 RegisterTotals with 18-col register, totals, blockers, preview, and status bar at ${width}px ${theme}`, async ({
      page,
    }) => {
      await page.setViewportSize({ width, height: width === 390 ? 844 : 900 });
      const { fixture, runId } = await setupSaeonPayrollRun(page, theme);
      const writes: string[] = [];
      page.on("request", request => {
        if (new URL(request.url()).pathname.startsWith("/api/v1/payroll/") && request.method() !== "GET") writes.push(request.url());
      });
      try {
        await page.goto(`/payroll/runs/${runId}`);
        const root = page.locator('[data-pattern="register-totals"]');
        await expect(root).toBeVisible();
        const expectedGroupLabel = `${saeonUniverse.entities[0]!.name.replace(/^\([^)]+\)|\([^)]+\)$/g, "").trim()} ${t("payroll.group")}`;
        await expect(root.getByRole("heading", { level: 1 })).toHaveText(t("payroll.title"));
        await expect(root).toContainText(`${expectedGroupLabel} · ${fmtMonth("2026-10")}`);
        await expect(root).toContainText("2,514,380,000");
        await expect(root).toContainText("412,906,300");
        await expect(root).toContainText("2,101,473,700");
        await expect(root).toContainText(t("payrollRun.blocked.exceptionsOpen", { count: saeonUniverse.payrollRun.missingBankAccountCount }));
        await expect(root).toContainText(t("payroll.run.openCard"));
        await expect(root.getByRole("button", { name: t("payroll.run.requestApproval"), exact: true })).toBeVisible();
        await expect(root).toContainText(saeonUniverse.hero.employeeNumber);
        await expect(root).toContainText(saeonUniverse.payrollRun.windowRows[0]!.place);
        await expect(root).toContainText(`${saeonUniverse.hero.gradeLabel} \u00B7 ${saeonUniverse.hero.roleLabel}`);
        await expect(root).toContainText(t("payroll.run.taxExempt"));
        await expect(root).toContainText(t("payroll.run.taxablePay"));
        await expect(root).toContainText(t("payroll.run.taxableDetail"));
        await expect(root).toContainText("3,367,000");
        await expect(root).toContainText(t("payroll.run.attendanceHolidaySplit", { worked: 18, holiday: 4 }));
        await expect(root).toContainText(t("payroll.run.rateNote.taxable", { rate: "4.5" }));
        await expect(root).toContainText(t("payroll.run.rateNote.taxable", { rate: "3.545" }));
        await expect(root).toContainText(t("payroll.run.rateNote.healthInsurance", { rate: "12.95" }));
        await expect(root).toContainText(t("payroll.run.rateNote.taxable", { rate: "0.9" }));
        await expect(root).toContainText(t("payroll.run.rateNote.simplifiedTax"));
        await expect(root).toContainText(t("payroll.run.rateNote.localIncomeTax", { rate: "10" }));
        await expect(root).toContainText(saeonUniverse.payrollRun.payDate);

        const table = root.getByRole("grid", { name: t("payroll.run.registerLabel"), exact: true });
        await expect(table.locator("tbody tr[data-id]")).toHaveCount(10);
        await expect(table.locator("tfoot tr")).toHaveCount(1);
        await expect(table.locator("tfoot")).toContainText("34,100,000");
        await expect(table.locator("tfoot")).toContainText("605,800");
        await expect(table.locator("tfoot")).toContainText("2,000,000");
        await expect(table).toContainText("32,322,528");

        const missingBankRow = table.locator("tbody tr[data-id]").nth(4);
        await expect(missingBankRow).not.toHaveAttribute("data-tone", /.+/);
        await expect(missingBankRow.locator('td[data-cell-tone="danger"]')).toHaveCount(1);

        if (width >= 1280) {
          await table.locator("tbody tr[data-id]").first().locator("label.check").click();
          const visibilityAtWidth = await page.evaluate(
            ({ vw, netHeaderLabel, precheckTitle }) => {
              const ths = [...document.querySelectorAll<HTMLElement>('table[role="grid"] thead tr:last-child th')];
              const netTh = ths.find(th => th.textContent?.trim() === netHeaderLabel);
              const firstNetTd = document.querySelector<HTMLElement>('table[role="grid"] tbody tr:first-child td[data-pin="end"]');
              const footNetTd = document.querySelector<HTMLElement>('table[role="grid"] tfoot [data-pin="end"]');
              const blocker = [...document.querySelectorAll<HTMLElement>("[data-pattern='register-totals'] bdi")].find(
                el => el.textContent?.trim() === precheckTitle,
              );
              const inView = (el: HTMLElement | null | undefined) => {
                if (!el) return false;
                const r = el.getBoundingClientRect();
                return r.width > 0 && r.left >= 0 && r.right <= vw + 1;
              };
              return {
                netHeaderInView: inView(netTh),
                firstNetCellInView: inView(firstNetTd),
                footSubtotalNetInView: inView(footNetTd),
                blockerInView: inView(blocker),
              };
            },
            {
              vw: width,
              netHeaderLabel: t("payroll.run.col.netPay"),
              precheckTitle: t("payroll.run.precheckTitle"),
            },
          );
          expect(visibilityAtWidth).toEqual({
            netHeaderInView: true,
            firstNetCellInView: true,
            footSubtotalNetInView: true,
            blockerInView: true,
          });
        }

        const groupSelectLabel = expectedGroupLabel;
        const groupSelectButton = root.getByRole("button", { name: new RegExp(t("payroll.group")) });
        await expect(groupSelectButton).toBeVisible();
        await expect(groupSelectButton).toHaveAttribute("aria-haspopup", "listbox");
        await expect(groupSelectButton).toContainText(groupSelectLabel);
        const selectBoxes = await root.locator("select").evaluateAll(els =>
          els.map(el => {
            const hiddenParent = el.closest('[aria-hidden="true"]');
            return {
              hidden: Boolean(hiddenParent),
              wrapperWidth: hiddenParent ? Math.round(hiddenParent.getBoundingClientRect().width) : Math.round(el.getBoundingClientRect().width),
            };
          }),
        );
        for (const box of selectBoxes) {
          expect(box.hidden && box.wrapperWidth <= 2).toBe(true);
        }
        if (width === 1440) {
          await groupSelectButton.click();
          const listbox = page.getByRole("listbox", { name: t("payroll.group") });
          await expect(listbox).toBeVisible();
          await expect(listbox.getByRole("option", { name: groupSelectLabel })).toBeVisible();
          await page.keyboard.press("Escape");
          await expect(listbox).toHaveCount(0);
        }

        if (width === 390) {
          const previewHeading = root.getByRole("heading", { name: t("payroll.run.previewTitle"), exact: true });
          const previewClipped = await previewHeading.evaluate(el => el.scrollWidth > el.clientWidth + 1);
          expect(previewClipped).toBe(false);

          const heights = await table.locator("tbody tr[data-id]").evaluateAll(rows =>
            rows.map(row => Math.round(row.getBoundingClientRect().height)),
          );
          for (const h of heights) {
            expect(h).toBeGreaterThanOrEqual(48);
            expect(h).toBeLessThanOrEqual(68);
          }

          const statOverlap = await root.locator("dl").first().evaluate(dl => {
            const boxes = [...dl.querySelectorAll<HTMLElement>("dt, dd")].map(el => ({
              text: el.textContent?.trim() ?? "",
              rect: el.getBoundingClientRect(),
            }));
            for (const box of boxes) {
              if (box.rect.right > window.innerWidth + 0.5) return box.text;
            }
            return null;
          });
          expect(statOverlap).toBeNull();

          await page.setViewportSize({ width: 320, height: 844 });
          await fits(page, `payroll-run-console/320-${theme}`);
          await page.setViewportSize({ width: 390, height: 844 });
        }

        const bleed = await page.evaluate(() => {
          const grid = document.querySelector<HTMLElement>("[data-pane-grid]");
          const main = document.getElementById("main");
          return {
            gridOverflow: grid ? grid.scrollWidth - grid.clientWidth : 0,
            mainOverflow: main ? main.scrollWidth - main.clientWidth : 0,
          };
        });
        expect(bleed.gridOverflow).toBeLessThanOrEqual(1);
        expect(bleed.mainOverflow).toBeLessThanOrEqual(1);

        await fits(page, `payroll-run-console/${width}-${theme}`);
        await expectAxe(page, `payroll-run-console/${width}-${theme}`);
        await withFullPage(page, () => shot(page, `${width}-payroll-${theme}`));

        expect(writes).toEqual([]);
        expect(fixture.unexpected).toEqual([]);
      } finally {
        await page.close();
        fixture.release();
      }
    });
  }
}

// A UI font that does not arrive in time leaves the document on system fonts, whose figures can be wider.
for (const width of [1440, 1280]) {
  test(`Console /payroll/runs/$id keeps every total inside its column with the fallback font at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const { fixture, runId } = await setupSaeonPayrollRun(page);
    await page.route("**/*.woff2", route => route.abort());
    try {
      await page.goto(`/payroll/runs/${runId}`);
      await expect(page.locator("html")).toHaveAttribute("data-font-fallback", "");
      const stats = page.locator('[data-pattern="register-totals"] dl').first();
      await expect(stats).toContainText("2,101,473,700");
      const fit = await stats.evaluate(dl => {
        const main = document.getElementById("main")!;
        const spills = [...dl.children].flatMap(cell => {
          const figure = cell.querySelector("dd")!;
          const range = document.createRange();
          range.selectNodeContents(figure);
          const text = range.getBoundingClientRect();
          const column = cell.getBoundingClientRect();
          return text.left < column.left - 0.5 || text.right > column.right + 0.5 ? [figure.textContent] : [];
        });
        return { spills, mainOverflow: main.scrollWidth - main.clientWidth };
      });
      expect(fit.spills).toEqual([]);
      expect(fit.mainOverflow).toBeLessThanOrEqual(1);
      expect(fixture.unexpected).toEqual([]);
    } finally {
      await page.close();
      fixture.release();
    }
  });
}

test("Console /payroll/runs/$id supports row selection, attention filter, search, pagination, preview toggle, and read-only sheets", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { fixture, runId } = await setupSaeonPayrollRun(page, "light");
  try {
    await page.goto(`/payroll/runs/${runId}`);
    const root = page.locator('[data-pattern="register-totals"]');
    const table = root.getByRole("grid", { name: t("payroll.run.registerLabel"), exact: true });
    await expect(table.locator("tbody tr[data-id]")).toHaveCount(10);

    await table.locator("tbody tr[data-id]").nth(4).click();
    await expect(root).toContainText("2,559,000");

    await table.locator("tbody tr[data-id]").nth(0).locator("label.check").click();
    await table.locator("tbody tr[data-id]").nth(1).locator("label.check").click();
    await expect(page.getByText(t("payroll.run.statusSelectedNet", { amount: fmtNumber(3_141_755 + 2_592_892) }))).toBeVisible();

    await root.getByRole("button", { name: t("payroll.run.viewCount", { count: 2 }), exact: true }).click();
    await expect(table.locator("tbody tr[data-id]")).toHaveCount(2);
    await expect(root).toContainText(t("payroll.run.personCount", { count: 757 }));
    await expect(page.getByText(t("payroll.run.statusTarget", { count: 757 }))).toBeVisible();
    await expect(
      root
        .getByRole("group", { name: t("payroll.run.filterLabel"), exact: true })
        .getByRole("button", { name: new RegExp(t("home.inbox.filter.all")) }),
    ).toContainText("757");

    await root
      .getByRole("group", { name: t("payroll.run.filterLabel"), exact: true })
      .getByRole("button", { name: new RegExp(t("home.inbox.filter.all")) })
      .click();
    await expect(table.locator("tbody tr[data-id]")).toHaveCount(10);

    await root.getByRole("searchbox", { name: t("payroll.run.findPlaceholder"), exact: true }).fill(saeonUniverse.hero.name);
    await expect(table.locator("tbody tr[data-id]")).toHaveCount(1);
    await root.getByRole("searchbox", { name: t("payroll.run.findPlaceholder"), exact: true }).fill(saeonUniverse.hero.employeeNumber);
    await expect(table.locator("tbody tr[data-id]")).toHaveCount(1);
    await root.getByRole("searchbox", { name: t("payroll.run.findPlaceholder"), exact: true }).fill("NO_SUCH_EMPLOYEE_99999");
    await expect(root).toContainText(t("payroll.run.noMatch"));
    await expect(root.getByRole("button", { name: t("payroll.run.nextPage", { count: 50 }), exact: true })).toHaveCount(0);
    await root.getByRole("button", { name: t("payroll.run.resetFilter"), exact: true }).click();
    await expect(table.locator("tbody tr[data-id]")).toHaveCount(10);

    await root.getByRole("button", { name: t("payroll.run.nextPage", { count: 50 }), exact: true }).click();
    await expect(root).toContainText(t("payroll.run.range", { from: 11, to: 60, total: 757 }));

    await root.getByRole("button", { name: t("payroll.run.previewToggle"), exact: true }).click();
    await expect(root.getByRole("heading", { name: t("payroll.run.previewTitle"), exact: true })).toHaveCount(0);

    await root.getByRole("button", { name: t("payroll.run.export"), exact: true }).click();
    await expect(page.getByRole("dialog", { name: t("payroll.run.exportSheetTitle") })).toBeVisible();
    await page.getByRole("button", { name: t("common.cancel"), exact: true }).click();

    await root.getByRole("button", { name: t("payroll.run.requestApproval"), exact: true }).click();
    await expect(page.getByRole("dialog", { name: t("payroll.run.submitSheetTitle") })).toBeVisible();
    await page.getByRole("button", { name: t("uiSheet.close"), exact: true }).last().click();

    expect(fixture.unexpected).toEqual([]);
  } finally {
    await page.close();
    fixture.release();
  }
});

for (const state of ["loading", "empty", "failed", "refused", "missing"] as const) {
  test(`Console /payroll/runs/$id handles ${state} state cleanly`, async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    const { fixture, runId, initialDetail } = await setupSaeonPayrollRun(page, "dark");
    let release!: () => void;
    const held = new Promise<void>(resolve => {
      release = resolve;
    });
    await page.route(`**/api/v1/payroll/runs/${runId}*`, async route => {
      if (state === "loading") await held;
      if (page.isClosed()) return;
      if (state === "empty") {
        return route.fulfill({
          json: {
            ...initialDetail,
            lines: [],
            lines_total: 0,
            exceptions_open: 0,
            exceptions_total: 0,
            calculation: null,
          },
        });
      }
      const status = state === "failed" ? 500 : state === "refused" ? 403 : 404;
      const code = state === "failed" ? "internal_error" : state === "refused" ? "forbidden" : "not_found";
      return route.fulfill({ status, json: failure(code) });
    });
    try {
      await page.goto(`/payroll/runs/${runId}`);
      const root = page.locator('[data-pattern="register-totals"]');
      await expect(root).toBeVisible();
      if (state === "loading") {
        await expect(root.locator('[aria-busy="true"]').last()).toBeVisible();
      } else if (state === "empty") {
        await expect(root).toContainText(t("payroll.run.emptyLines"));
      } else if (state === "refused") {
        await expect(root.getByRole("region", { name: t("common.denied.title.plain") })).toBeVisible();
      } else if (state === "failed") {
        await expect(root.getByRole("button", { name: t("common.retry"), exact: true })).toBeVisible({ timeout: 15_000 });
      } else {
        await expect(root).toContainText(t("common.read.notFound.title"));
      }
      await fits(page, `payroll-run-console/${state}`);
      await expectAxe(page, `payroll-run-console/${state}`);
      expect(fixture.unexpected).toEqual([]);
    } finally {
      await page.close();
      release();
      fixture.release();
    }
  });
}

test("Console /payroll/runs/$id latches 403 refusal across keepPreviousData pagination", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { fixture, runId } = await setupSaeonPayrollRun(page, "light");
  let callCount = 0;
  await page.route(`**/api/v1/payroll/runs/${runId}*`, route => {
    callCount++;
    if (callCount === 1) return route.fulfill({ json: saeonPayrollRunDetail({ offset: 0, limit: 50 }) });
    return route.fulfill({ status: 403, json: failure("forbidden") });
  });
  try {
    await page.goto(`/payroll/runs/${runId}`);
    const root = page.locator('[data-pattern="register-totals"]');
    await expect(root).toContainText(fmtNumber(2_101_473_700));
    await root.getByRole("button", { name: t("payroll.run.nextPage", { count: 50 }), exact: true }).click();
    await expect(root.getByRole("region", { name: t("common.denied.title.plain") })).toBeVisible({ timeout: 15_000 });
    await expect(root.getByRole("heading", { name: t("payroll.run.previewTitle"), exact: true })).toHaveCount(0);
    expect(fixture.unexpected).toEqual([]);
  } finally {
    await page.close();
    fixture.release();
  }
});

test("Console /payroll/runs/$id handles attention filter without loop when missing_bank_account_count is 0 and line has ACCOUNT_VERIFICATION", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { fixture, runId } = await setupSaeonPayrollRun(page, "light");
  const pageErrors: string[] = [];
  page.on("pageerror", err => pageErrors.push(err.message));

  const base = saeonPayrollRunDetail({ offset: 0, limit: 50 });
  const modifiedLines = base.lines.map((line, index) =>
    index === 0
      ? {
          ...line,
          bank_account_registered: true,
          calculation_status: "BLOCKED_LEGAL_GATE" as const,
          blockers: ["ACCOUNT_VERIFICATION"],
        }
      : {
          ...line,
          bank_account_registered: true,
          calculation_status: "READY_FOR_REVIEW" as const,
          blockers: [],
        },
  );
  const runRequests: string[] = [];
  await page.route(`**/api/v1/payroll/runs/${runId}*`, route => {
    runRequests.push(route.request().url());
    return route.fulfill({
      json: {
        ...base,
        lines: modifiedLines,
        lines_total: modifiedLines.length,
        missing_bank_account_count: 0,
        exceptions_open: 1,
        exceptions_total: 1,
      },
    });
  });

  try {
    await page.goto(`/payroll/runs/${runId}`);
    const root = page.locator('[data-pattern="register-totals"]');
    const table = root.getByRole("grid", { name: t("payroll.run.registerLabel"), exact: true });
    await expect(table.locator("tbody tr[data-id]")).toHaveCount(10);
    expect(runRequests).toHaveLength(1);

    const filterGroup = root.getByRole("group", { name: t("payroll.run.filterLabel"), exact: true });
    const attentionTab = filterGroup.getByRole("button", { name: new RegExp(t("payroll.run.attentionFilter")) });
    await expect(attentionTab).toContainText("1");
    await attentionTab.click();

    await expect(table.locator("tbody tr[data-id]")).toHaveCount(1);
    await expect(table.locator("tbody tr[data-id]").first()).toContainText(modifiedLines[0]!.employee_display_name);
    await page.waitForTimeout(250);
    expect(runRequests).toHaveLength(1);
    expect(pageErrors).toEqual([]);
    expect(fixture.unexpected).toEqual([]);
  } finally {
    await page.close();
    fixture.release();
  }
});

test("Console /payroll/runs/$id avoids noMatch flicker and keeps preview visible during IME composition, delayed search, and delayed missing_bank_only from page 3", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { fixture, runId, initialDetail } = await setupSaeonPayrollRun(page, "light");
  const page1Ids = new Set(initialDetail.lines.map(l => l.id));
  const page2Detail = saeonPayrollRunDetail({ offset: 10, limit: 50 });
  const page2OnlyEmployee = page2Detail.lines.find(l => !page1Ids.has(l.id))!;

  let delayNextFilter = false;
  await page.route(`**/api/v1/payroll/runs/${runId}*`, async route => {
    const query = new URL(route.request().url()).searchParams;
    const offset = Number(query.get("offset") ?? 0);
    const limit = Number(query.get("limit") ?? 50);
    const missing_bank_only = query.get("missing_bank_only") === "true";
    const attention_only = query.get("attention_only") === "true";
    const q = query.get("q") ?? undefined;
    if (delayNextFilter && (q || missing_bank_only || attention_only)) {
      await new Promise(resolve => setTimeout(resolve, 180));
    }
    if (page.isClosed()) return;
    return route.fulfill({ json: saeonPayrollRunDetail({ offset, limit, missing_bank_only, attention_only, q }) });
  });

  try {
    await page.goto(`/payroll/runs/${runId}`);
    const root = page.locator('[data-pattern="register-totals"]');
    const table = root.getByRole("grid", { name: t("payroll.run.registerLabel"), exact: true });
    await expect(table.locator("tbody tr[data-id]")).toHaveCount(10);

    await page.evaluate(
      ({ noMatchText, previewTitleText }) => {
        const target = document.querySelector('[data-pattern="register-totals"]');
        if (!target) throw new Error("missing register-totals root");
        const events: string[] = [];
        const recordIfBad = () => {
          const text = target.textContent ?? "";
          if (text.includes(noMatchText)) events.push("NO_MATCH_FLASH");
          const hasPreview = [...target.querySelectorAll("h2, h3")].some(el => el.textContent?.trim() === previewTitleText);
          if (!hasPreview) events.push("PREVIEW_DISAPPEARED");
        };
        const obs = new MutationObserver(recordIfBad);
        obs.observe(target, { childList: true, subtree: true, characterData: true });
        (window as unknown as { __flickerEvents: string[]; __stopFlickerObs: () => void }).__flickerEvents = events;
        (window as unknown as { __stopFlickerObs: () => void }).__stopFlickerObs = () => obs.disconnect();
      },
      { noMatchText: t("payroll.run.noMatch"), previewTitleText: t("payroll.run.previewTitle") },
    );

    const jamo = saeonUniverse.hero.name.normalize("NFD").slice(0, 1);
    const searchbox = root.getByRole("searchbox", { name: t("payroll.run.findPlaceholder"), exact: true });
    await searchbox.evaluate((el, val) => {
      const input = el as HTMLInputElement;
      input.focus();
      input.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
      const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
      setter.call(input, val);
      input.dispatchEvent(new Event("input", { bubbles: true }));
    }, jamo);
    await page.waitForTimeout(150);
    await expect(table.locator("tbody tr[data-id]")).toHaveCount(10);
    await searchbox.evaluate(el => {
      const input = el as HTMLInputElement;
      const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
      setter.call(input, "");
      input.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true, data: "" }));
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });

    delayNextFilter = true;
    await searchbox.fill(page2OnlyEmployee.employee_display_name);
    await expect(table.locator("tbody tr[data-id]")).toHaveCount(1);
    await expect(table.locator("tbody tr[data-id]").first()).toContainText(page2OnlyEmployee.employee_display_name);
    await searchbox.fill("");
    await expect(table.locator("tbody tr[data-id]")).toHaveCount(10);

    await root.getByRole("button", { name: t("payroll.run.nextPage", { count: 50 }), exact: true }).click();
    await expect(root).toContainText(t("payroll.run.range", { from: 11, to: 60, total: 757 }));
    await root.getByRole("button", { name: t("payroll.run.nextPage", { count: 50 }), exact: true }).click();
    await expect(root).toContainText(t("payroll.run.range", { from: 61, to: 110, total: 757 }));

    await root.getByRole("button", { name: t("payroll.run.viewCount", { count: 2 }), exact: true }).click();
    await expect(table.locator("tbody tr[data-id]")).toHaveCount(2);

    const flickerEvents = await page.evaluate(() => {
      const w = window as unknown as { __flickerEvents: string[]; __stopFlickerObs: () => void };
      w.__stopFlickerObs();
      return w.__flickerEvents;
    });
    expect(flickerEvents).toEqual([]);
    expect(fixture.unexpected).toEqual([]);
  } finally {
    await page.close();
    fixture.release();
  }
});

test("Console /payroll/runs/$id keeps close-blocking attendance warning and pinned net pay visible at 1280px when run is STAGED", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  const { fixture, runId, initialDetail } = await setupSaeonPayrollRun(page, "light");
  await mockRoute(page, "get", "/api/v1/payroll/runs/{id}", {
    status: 200,
    json: {
      ...initialDetail,
      run: { ...initialDetail.run, status: "STAGED" },
      missing_bank_account_count: 0,
      exceptions_open: 0,
      exceptions_total: 0,
      calculation: initialDetail.calculation ? { ...initialDetail.calculation, payable: true, blocked_lines: 0 } : null,
      lines: initialDetail.lines.map(line => ({
        ...line,
        bank_account_registered: true,
        calculation_status: "READY_FOR_REVIEW" as const,
        blockers: [],
      })),
    },
  });
  try {
    await page.goto(`/payroll/runs/${runId}`);
    const root = page.locator('[data-pattern="register-totals"]');
    await expect(root).toBeVisible();
    await expect(root).toContainText(t("payroll.run.attendanceNotClosedChip"));
    await expect(root).toContainText(t("payroll.run.attendanceNotClosedNote"));
    const check = await page.evaluate(
      ({ chipLabel, netLabel }) => {
        const chip = [...document.querySelectorAll<HTMLElement>("[data-pattern='register-totals'] .chip")].find(
          el => el.textContent?.trim() === chipLabel,
        );
        const netTh = [...document.querySelectorAll<HTMLElement>('table[role="grid"] thead tr:last-child th')].find(
          th => th.textContent?.trim() === netLabel,
        );
        const chipRect = chip?.getBoundingClientRect();
        const netRect = netTh?.getBoundingClientRect();
        return {
          chipVisible: Boolean(chipRect && chipRect.width > 0 && chipRect.right <= 1280 && chipRect.bottom <= 800),
          netVisible: Boolean(netRect && netRect.width > 0 && netRect.right <= 1280),
        };
      },
      {
        chipLabel: t("payroll.run.attendanceNotClosedChip"),
        netLabel: t("payroll.run.col.netPay"),
      },
    );
    expect(check).toEqual({ chipVisible: true, netVisible: true });
    await fits(page, "payroll-run-console/1280-staged");
    await expectAxe(page, "payroll-run-console/1280-staged");
    expect(fixture.unexpected).toEqual([]);
  } finally {
    await page.close();
    fixture.release();
  }
});

test("schedule an afternoon transfer on the company's pay date", async ({ page }) => {
  const { fixture, runId, initialDetail } = await setupSaeonPayrollRun(page);
  const payDate = "2026-11-10";
  await page.clock.install({ time: new Date(payDate + "T10:30:00+09:00") });
  const detail = { ...initialDetail, run: { ...initialDetail.run, status: "APPROVED" as const, pay_date: payDate } };
  const requests: string[] = [];
  const disbursement = (scheduled_at: string) => ({
    run_id: runId, id: id(88), status: "SCHEDULED" as const, scheduled_at, attested_by: null,
    attested_at: null, reason: null, created_at: payDate + "T10:30:00+09:00", updated_at: payDate + "T10:30:00+09:00",
  });
  await mockRoute(page, "get", "/api/v1/payroll/runs/{id}", () => ({
    status: 200, json: requests.length ? { ...detail, run: { ...detail.run, status: "DISBURSEMENT_SCHEDULED" as const },
      disbursement: disbursement(requests[0]!) } : detail,
  }));
  await mockRoute(page, "post", "/api/v1/payroll/runs/{id}/schedule-disbursement", req => {
    const scheduledAt: string = req.postDataJSON().scheduled_at;
    requests.push(scheduledAt);
    return { status: 201, json: disbursement(scheduledAt) };
  });
  try {
    await page.goto(`/payroll/runs/${runId}`);
    await page.getByRole("button", { name: t("payrollRun.cta.scheduleDisbursement"), exact: true }).click();
    const dialog = page.getByRole("dialog");
    await expect(dialog.getByLabel(t("payrollRun.disbursement.scheduledAt")).first()).toHaveValue(fmtDateInput(payDate));
    const time = dialog.getByLabel(t("payrollRun.disbursement.time"));
    await time.fill("09:00");
    await expect(dialog.locator('button[type="submit"]')).toHaveCount(0);
    await time.fill("15:45");
    await dialog.locator('button[type="submit"]').click();
    await expect.poll(() => requests).toEqual([payDate + "T15:45:00+09:00"]);
    await expect(dialog).toBeHidden();
    const reloadDetail = page.waitForResponse(response => new URL(response.url()).pathname === `/api/v1/payroll/runs/${runId}`
      && response.request().method() === "GET" && response.ok());
    await page.reload();
    expect((await (await reloadDetail).json()).run.status).toBe("DISBURSEMENT_SCHEDULED");
    // Advance the installed browser clock through the setup-status hold after a full navigation.
    await page.clock.runFor(2_000);
    await expect(page.getByRole("button", { name: t("payrollRun.cta.attestDisbursement"), exact: true })).toBeVisible();
  } finally { fixture.release(); }
});

test("review payroll exceptions beyond the first fifty employees", async ({ page }) => {
  const { fixture, runId } = await setupSaeonPayrollRun(page);
  const items = Array.from({ length: 51 }, (_, index) => ({
    id: id(index + 1), run_id: runId, line_id: id(index + 201), employee_id: index === 50 ? id(151) : null,
    employee_display_name: `Employee ${index + 1}`, kind: "OVERTIME_ALLOWANCE" as const,
    severity: "warn" as const, status: "OPEN" as const, summary_ko: "Review overtime allowance",
    resolved_by: null, resolved_at: null, resolved_reason: null, carried_from_run_id: null,
    created_at: "2026-11-01T00:00:00Z", amount_delta_won: null, detail: {}, linked_refs: [],
  }));
  await mockRoute(page, "get", "/api/v1/payroll/runs/{id}/exceptions", request => {
    const offset = Number(new URL(request.url()).searchParams.get("offset"));
    return { status: 200, json: { items: items.slice(offset, offset + 50), offset, limit: 50, total: 51, open: 51 } };
  });
  try {
    await page.goto(`/payroll/runs/${runId}`);
    await page.getByRole("button", { name: t("payrollRun.tool.exceptions"), exact: true }).first().click();
    await expect(page.getByText("Employee 50", { exact: true })).toBeVisible();
    const pager = page.getByRole("navigation", { name: t("common.page.label") });
    await pager.filter({ hasText: t("common.page.range", { from: 1, to: 50, total: 51 }) })
      .getByRole("button", { name: t("common.page.next") }).click();
    const employee = page.getByText("Employee 51", { exact: true });
    await expect(employee).toBeVisible();
    const cardLink = page.getByRole("link", { name: t("payroll.run.openCard"), exact: true })
      .and(page.locator(`a[href="/people/${id(151)}"]`));
    await expect(cardLink).toBeVisible();
    await pager.filter({ hasText: t("common.page.range", { from: 51, to: 51, total: 51 }) })
      .getByRole("button", { name: t("common.page.prev") }).click();
    await expect(page.getByText("Employee 1", { exact: true })).toBeVisible();
  } finally { fixture.release(); }
});

for (const method of ["verified amounts", "monthly declarations", "employer assessment"] as const) {
  test(`verify wage sources from the payroll run using ${method}`, async ({ page }) => {
  const { fixture, runId, initialDetail } = await setupSaeonPayrollRun(page);
  const line = initialDetail.lines[0]!;
  const initial = { ...initialDetail, run: { ...initialDetail.run, status: "ATTENDANCE_CLOSED" as const } };
  const receipt = method === "employer assessment" ? { assessment_month: "2026-06", legal_entity_id: id(200), workplace_id: id(201), evidence_ref: "AGENCY-JUNE",
    employment_stabilization: null, workers_compensation: { method: "INDIVIDUAL" as const, assessment_base_won: 3000000, rate_ppm: 5400,
      commuting_rate_ppm: 600, amount_won: 16200, industry_code: "907", employer_class: null, requires_agency_amount: false,
      statutory_source: "https://www.moel.go.kr/info/lawinfo/instruction/view.do?bbs_seq=20251201757" } } : null;
  const revised = { ...initialDetail, lines: [{ ...line, wage_source_ref: "PAY-JUNE-A", wage_source_revision: 1, employer_contributions: receipt }, ...initialDetail.lines.slice(1)] };
  const receipts: unknown[] = [];
  await mockRoute(page, "get", "/api/v1/payroll/runs/{id}", () => ({ status: 200, json: receipts.length ? revised : initial }));
  await mockRoute(page, "post", "/api/v1/payroll/runs/{id}/wage-sources", request => {
    receipts.push(request.postDataJSON());
    return { status: 200, json: revised };
  });
  try {
    await page.goto(`/payroll/runs/${runId}`);
    await page.getByRole("button", { name: t("payrollRun.cta.calculate"), exact: true }).click();
    const dialog = page.getByRole("dialog");
    const input = dialog.getByLabel(t("payrollRun.source.label"));
    await input.setInputFiles({ name: "wages.csv", mimeType: "text/csv", buffer: Buffer.from("bad header") });
    await expect(dialog.getByText(t("payrollRun.source.rowError", { row: 1 })).first()).toBeVisible();
    await expect(dialog.locator('button[type="submit"]')).toHaveCount(0);
    const download = page.waitForEvent("download");
    await dialog.getByRole("button", { name: t("payrollRun.source.template") }).click();
    const template = await (await download).createReadStream();
    const parts = [];
    for await (const part of template!) parts.push(part);
    const [header] = Buffer.concat(parts).toString("utf8").split("\r\n");
    const tax = method !== "monthly declarations"
      ? { table_version: "NTS-V1", monthly_income_tax_won: "74350", local_income_tax_won: "7430" }
      : { withholding_wage_won: "3000000", family_count: "3", children_8_to_20: "1",
          election_percent: "100", secondary_workplace: "false", local_discard_sub_ten_won: "true" };
    const fields: Record<string, string | undefined | null> = { employee_id: line.employee_id, employee_number: line.employee_number,
      source_ref: "PAY-JUNE-A", expected_revision: "0", monthly_gross_pay_won: "3000000", base_pay_won: "3000000", ...tax };
    if (method === "employer assessment") Object.assign(fields, {
      legal_entity_id: id(200), workplace_id: id(201), insurance_assessment_month: "2026-06",
      insurance_evidence_ref: "AGENCY-JUNE", stabilization_method: "PUBLISHED", stabilization_base_won: "3000000",
      stabilization_class: "BELOW150", accident_method: "INDIVIDUAL", accident_base_won: "3000000",
      accident_industry_code: "907", accident_commuting_covered: "true", accident_assigned_industry_ppm: "4800",
    });
    const row = header!.replace(/^\uFEFF/, "").split(",").map(key => fields[key] ?? "");
    await input.setInputFiles({ name: "wages.csv", mimeType: "text/csv", buffer: Buffer.from(header + "\r\n" + row.join(",")) });
    await expect(dialog.getByText(t("payrollRun.source.ready", { count: 1 }))).toBeVisible();
    await dialog.locator('button[type="submit"]').click();
    await expect(dialog).toBeHidden();
    expect(receipts).toMatchObject([{ wage_sources: [{ employee_id: line.employee_id, expected_revision: 0, source_ref: "PAY-JUNE-A",
      payroll: method === "employer assessment" ? { employer_insurance: { workers_compensation: {
        method: "INDIVIDUAL", assigned_industry_rate_ppm: 4800 }, employment_stabilization: { employer_class: "BELOW150" } } }
      : method === "verified amounts" ? { nts_tax_row: { monthly_income_tax_won: 74350 } } :
        { resident_monthly_annex: { withholding_wage_won: 3000000, family_count: 3, children_8_to_20: 1, secondary_workplace: false } } }] }]);
    await page.reload();
    await expect(page.getByText("PAY-JUNE-A", { exact: true })).toBeVisible();
    if (method === "employer assessment") {
      await expect(page.getByText(t("payrollRun.employer.reference", { month: "2026-06", reference: "AGENCY-JUNE" }))).toBeVisible();
      const premium = page.getByText(/16,200.*907.*600/);
      await expect(premium).toContainText("5,400");
      await expect(premium).toContainText("3,000,000");
    }
  } finally { fixture.release(); }
});
}

test("download the selected employee's overtime settlement receipts", async ({ page }) => {
  const { fixture, runId, initialDetail } = await setupSaeonPayrollRun(page);
  await mockRoute(page, "get", "/api/v1/payroll/runs/{id}", { status: 200, json: { ...initialDetail, lines: [
    { ...initialDetail.lines[0]!, wage_source_ref: "PAY-JUNE-A", wage_source_revision: 2, overtime_reconciled: true }, ...initialDetail.lines.slice(1),
  ] } });
  const queries: (string | null)[] = [];
  await mockRoute(page, "get", "/api/v1/payroll/runs/{id}/wage-sources", request => {
    queries.push(new URL(request.url()).searchParams.get("employee_id"));
    return { status: 200, json: [{ id: id(99), source_ref: "PAY-JUNE-A", source_revision: 2, due_won: 5000, prior_won: 50000,
      work_date: "2026-06-02", from_minutes: 1080, to_minutes: 1140, pay_component: "OVERTIME",
      entry_id: id(3), evidence_kind: "DECISION", evidence_id: id(4), imported_won: 50000,
      entitlement_won: 55000, adjustment_won: 5000, prior_id: id(98) }] };
  });
  try {
    await page.goto(`/payroll/runs/${runId}`);
    const result = page.waitForEvent("download");
    await page.getByRole("button", { name: t("payrollRun.source.receipts") }).click();
    const download = await result;
    expect(download.suggestedFilename()).toBe("overtime-settlements.csv");
    const stream = await download.createReadStream();
    const chunks = [];
    for await (const chunk of stream!) chunks.push(chunk);
    const csv = Buffer.concat(chunks).toString("utf8");
    expect(csv).toContain("prior_won,adjustment_won,due_won");
    expect(csv).toContain("PAY-JUNE-A,2");
    expect(queries).toEqual([initialDetail.lines[0]!.employee_id]);
  } finally { fixture.release(); }
});

test("narrow the register to one of the run's own workplaces, starting from the payroll home's workplace, with provisional lines marked", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { fixture, runId } = await setupSaeonPayrollRun(page);
  const [first] = saeonUniverse.entities;
  const site = first!.workplaces[1]!;
  const asked: { workplace_id: string | null; legal_entity_id: string | null }[] = [];
  // The register's workplace filter ships dark until its board is approved.
  await mockRoute(page, "get", "/api/v1/release-toggles", { status: 200, json: { enabled: ["payroll-register-filters"] } });
  await mockRoute(page, "get", "/api/v1/org-structure", { status: 200, json: saeonOrgStructure() });
  await mockRoute(page, "get", "/api/v1/payroll/runs/{id}", request => {
    const query = new URL(request.url()).searchParams;
    const narrowed = { workplace_id: query.get("workplace_id"), legal_entity_id: query.get("legal_entity_id") };
    const detail = saeonPayrollRunDetail({ offset: 0, limit: 50 });
    // The one-line read for the run's own headcount is not a register read.
    if (query.get("limit") === "1") return { status: 200, json: detail };
    asked.push(narrowed);
    const lines = (narrowed.workplace_id ? detail.lines.slice(0, 2) : detail.lines)
      .map((line, index) => ({ ...line, provisional: index === 0, provisional_rate_codes: index === 0 ? ["LONG_TERM_CARE"] : [] }));
    return { status: 200, json: { ...detail, lines, lines_total: lines.length === 2 ? 2 : detail.lines_total } };
  });
  try {
    await page.goto(`/payroll/runs/${runId}?workplace=${site.id}`);
    const root = page.locator('[data-pattern="register-totals"]');
    const rows = root.getByRole("grid", { name: t("payroll.run.registerLabel"), exact: true }).locator("tbody tr[data-id]");
    await expect(rows).toHaveCount(2);
    expect(asked.at(-1)).toEqual({ workplace_id: site.id, legal_entity_id: null });
    await expect(rows.first()).toContainText(t("payroll.run.provisionalBadge"));
    await expect(rows.nth(1)).not.toContainText(t("payroll.run.provisionalBadge"));
    await expect(root.getByText(t("payroll.run.wholeRunNote"))).toBeVisible();

    await expect(root.getByRole("button", { name: new RegExp(`${t("payroll.entity")}$`) })).toHaveCount(0);
    const workplace = root.getByRole("button", { name: new RegExp(`${t("payroll.home.filter.workplace")}$`) });
    await workplace.click();
    const options = page.getByRole("listbox", { name: t("payroll.home.filter.workplace") }).getByRole("option");
    await expect(options).toHaveText([t("payroll.home.filter.allWorkplaces"), ...first!.workplaces.map(wp => wp.name)]);
    await page.getByRole("option", { name: first!.workplaces[0]!.name, exact: true }).click();
    await expect.poll(() => asked.at(-1)).toEqual({ workplace_id: first!.workplaces[0]!.id, legal_entity_id: null });
    await expect(page).toHaveURL(new RegExp(`workplace=${first!.workplaces[0]!.id}`));

    await workplace.click();
    await page.getByRole("listbox", { name: t("payroll.home.filter.workplace") }).getByRole("option", { name: t("payroll.home.filter.allWorkplaces"), exact: true }).click();
    await expect(rows).toHaveCount(10);
    expect(asked.at(-1)).toEqual({ workplace_id: null, legal_entity_id: null });
    await expect(page).not.toHaveURL(/workplace=/);
    await expect(root.getByText(t("payroll.run.wholeRunNote"))).toHaveCount(0);
    expect(fixture.unexpected).toEqual([]);
  } finally { fixture.release(); }
});

test("issue payslips and see who waits for an account link, in the receipt and the delivery pane", async ({ page }) => {
  const { fixture, runId, initialDetail } = await setupSaeonPayrollRun(page);
  const [linked, waiting] = initialDetail.lines;
  const summary = {
    run_id: runId, issued: 1, acknowledged: 0, total: 1, limit: 50, offset: 0,
    items: [{ line_id: linked!.id, employee_id: linked!.employee_id ?? id(72), employee_display_name: linked!.employee_display_name, employee_number: null, inbox_doc_id: id(71), issued_at: "2026-11-25T01:00:00Z", acknowledged_at: null }],
    unlinked_employees: [{ line_id: waiting!.id, employee_id: waiting!.employee_id, employee_display_name: waiting!.employee_display_name }],
  };
  let issued = false;
  await mockRoute(page, "get", "/api/v1/payroll/runs/{id}", () => ({
    status: 200, json: { ...initialDetail, run: { ...initialDetail.run, status: issued ? "ISSUED" as const : "PAID" as const } },
  }));
  await mockRoute(page, "post", "/api/v1/payroll/runs/{id}/issue-payslips", () => { issued = true; return { status: 200, json: summary }; });
  await mockRoute(page, "get", "/api/v1/payroll/runs/{id}/payslip-delivery", { status: 200, json: summary });
  await mockRoute(page, "get", "/api/v1/payroll/runs/{id}/professional-validation", { status: 200, json: { pay_date: "2026-11-25", calculation_version: null, rate_table_version: "reviewed", legacy_record: false, latest: null } });
  try {
    await page.goto(`/payroll/runs/${runId}`);
    await page.getByRole("button", { name: t("payrollRun.cta.issuePayslips"), exact: true }).click();
    await page.getByRole("dialog").getByRole("button", { name: commitLabel({ kind: "payrollRun", mode: "issue" }), exact: true }).click();
    await expect(page.getByText(t("payrollRun.issuePayslips.doneWaiting", { issued: 1, waiting: 1 })).first()).toBeVisible();
    await page.getByRole("button", { name: t("payrollRun.tool.delivery"), exact: true }).first().click();
    const unlinked = page.getByRole("region", { name: t("payrollRun.delivery.unlinkedTitle", { count: 1 }), exact: true });
    await expect(unlinked).toContainText(t("payrollRun.delivery.unlinkedTag"));
    await expect(unlinked).toContainText(waiting!.employee_display_name);
    expect(fixture.unexpected).toEqual([]);
  } finally { fixture.release(); }
});

// Moving the register to another month: while that month's run is looked up, the run on screen shows none of its totals
// and offers none of its actions (nothing reads as the other month's); a month that has a run opens that run, with its
// own totals; a month with none says so; and back on the open run's own month, its totals and actions return.
test("another month's register hides this run's totals and actions while it is looked up, then opens that month's run or says it has none", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { fixture, runId, initialDetail } = await setupSaeonPayrollRun(page);
  let release!: () => void;
  const held = new Promise<void>(done => { release = done; });
  const lookups: (string | null)[] = [];
  const november = { ...initialDetail.run, id: id(8611), attribution_month: "2026-11", source_label: "2026-11" };
  await mockRoute(page, "get", "/api/v1/payroll/runs", async request => {
    const month = new URL(request.url()).searchParams.get("attribution_month");
    lookups.push(month);
    await held;
    const items = month === "2026-11" ? [november] : [];
    return { status: 200, json: { items, total: items.length, limit: 50, offset: 0 } };
  });
  const novemberNet = 1_234_567;
  await page.route(`**/api/v1/payroll/runs/${november.id}*`, route => route.fulfill({
    json: { ...initialDetail, run: november, calculation: { ...initialDetail.calculation!, total_net_won: novemberNet } },
  }));
  try {
    await page.goto(`/payroll/runs/${runId}`);
    const root = page.locator('[data-pattern="register-totals"]');
    const octoberNet = fmtNumber(initialDetail.calculation!.total_net_won!);
    await expect(root.getByRole("grid", { name: t("payroll.run.registerLabel"), exact: true }).locator("tbody tr[data-id]")).toHaveCount(10);
    await expect(root.getByText(octoberNet).first()).toBeVisible();
    const approve = root.getByRole("button", { name: t("payroll.run.requestApproval"), exact: true });
    const exportButton = root.getByRole("button", { name: t("payroll.run.export"), exact: true });
    await expect(approve).toBeVisible();
    await expect(exportButton).toBeVisible();

    await root.getByRole("button", { name: t("attendanceRecords.toolbar.nextMonth"), exact: true }).click();
    await expect.poll(() => lookups).toContain("2026-11");
    await expect(root.getByText(octoberNet)).toHaveCount(0);
    await expect(approve).toHaveCount(0);
    await expect(exportButton).toHaveCount(0);

    release();
    await expect(page).toHaveURL(new RegExp(`/payroll/runs/${november.id}`));
    await expect(root.getByText(fmtNumber(novemberNet)).first()).toBeVisible();
    await expect(root.getByText(octoberNet)).toHaveCount(0);
    await expect(approve).toBeVisible();

    await root.getByRole("button", { name: t("attendanceRecords.toolbar.nextMonth"), exact: true }).click();
    await expect(root.getByText(t("payroll.run.emptyPeriod", { month: fmtMonth("2026-12") }))).toBeVisible();
    await expect(root.getByText(fmtNumber(novemberNet))).toHaveCount(0);
    await expect(approve).toHaveCount(0);

    await root.getByRole("button", { name: t("attendanceRecords.toolbar.prevMonth"), exact: true }).click();
    await expect(approve).toBeVisible();
    await expect(root.getByText(fmtNumber(novemberNet)).first()).toBeVisible();
    expect(fixture.unexpected).toEqual([]);
  } finally {
    release();
    fixture.release();
  }
});

// The register's "needs check" filter asks the server for the lines that need a check, so one on a later page is found
// rather than the filter looking only at the page on screen.
test("the needs-check filter asks the server for the lines that need a check", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { fixture, runId } = await setupSaeonPayrollRun(page);
  const reads: URLSearchParams[] = [];
  await page.route(`**/api/v1/payroll/runs/${runId}?*`, route => { reads.push(new URL(route.request().url()).searchParams); return route.fallback(); });
  try {
    await page.goto(`/payroll/runs/${runId}`);
    const root = page.locator('[data-pattern="register-totals"]');
    const rows = root.getByRole("grid", { name: t("payroll.run.registerLabel"), exact: true }).locator("tbody tr[data-id]");
    await expect(rows).toHaveCount(10);
    // At least one line that needs a check is not among the ten the register first draws: only the server finds it.
    const firstDrawn = saeonPayrollRunDetail({ offset: 0, limit: 50 }).lines.slice(0, 10).map(line => line.id);
    const needing = saeonPayrollRunDetail({ offset: 0, limit: 50, attention_only: true }).lines;
    const offScreen = needing.find(line => !firstDrawn.includes(line.id));
    expect(offScreen).toBeDefined();
    await root.getByRole("group", { name: t("payroll.run.filterLabel"), exact: true })
      .getByRole("button", { name: new RegExp(t("payroll.run.attentionFilter")) }).click();
    await expect.poll(() => reads.some(read => read.get("attention_only") === "true")).toBe(true);
    await expect(rows.filter({ hasText: offScreen!.employee_display_name })).toHaveCount(1);
    await expect(rows).toHaveCount(needing.length);
    expect(fixture.unexpected).toEqual([]);
  } finally {
    fixture.release();
  }
});

// Before its board is approved the register's workplace filter is dark: a workplace in the address narrows nothing,
// and no workplace choice is offered.
test("with the register filters dark, a workplace in the address narrows nothing", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { fixture, runId } = await setupSaeonPayrollRun(page);
  const site = saeonUniverse.entities[0]!.workplaces[1]!;
  const reads: URLSearchParams[] = [];
  await page.route(`**/api/v1/payroll/runs/${runId}*`, route => { reads.push(new URL(route.request().url()).searchParams); return route.fallback(); });
  try {
    await page.goto(`/payroll/runs/${runId}?workplace=${site.id}`);
    const root = page.locator('[data-pattern="register-totals"]');
    await expect(root.getByRole("grid", { name: t("payroll.run.registerLabel"), exact: true }).locator("tbody tr[data-id]")).toHaveCount(10);
    expect(reads.length).toBeGreaterThan(0);
    expect(reads.every(read => !read.has("workplace_id"))).toBe(true);
    await expect(root.getByRole("button", { name: new RegExp(`${t("payroll.home.filter.workplace")}$`) })).toHaveCount(0);
    await expect(root.getByText(t("payroll.run.wholeRunNote"))).toHaveCount(0);
    expect(fixture.unexpected).toEqual([]);
  } finally {
    fixture.release();
  }
});

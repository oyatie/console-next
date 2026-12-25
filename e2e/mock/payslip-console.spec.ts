// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtMinutes, fmtMonth, fmtNumber } from "@console/i18n/format";
import { EXPERIENCE_KEY } from "../../apps/web/src/lib/prefs";
import { MAX_RETRY_AFTER_MS } from "../../apps/web/src/lib/react/query-defaults";
import { expectAxe, fits } from "../a11y";
import { test } from "../locale-fixture";
import { shot, withFullPage } from "../shots";
import { installFaultClock } from "../states/fault-clock";
import { screens } from "../states/registry";
import { failure, screenAccess } from "./fixtures";
import { mockRoute } from "./route";
import {
  saeonHeroPayslipDetail,
  saeonHeroPayslipDocs,
  saeonHeroToken,
  saeonHeroUser,
  saeonPayrollRow,
  saeonUniverse,
} from "./saeon";
import { mockScreen } from "./screen";

test.beforeAll(() => loadCatalog("ko"));
const shellBottomBar = (page: Page) => page.getByRole("navigation", { name: t("shell.nav"), exact: true });

async function setExperience(page: Page, experience: "console", theme: "light" | "dark" = "light") {
  await page.addInitScript(
    ({ expKey, expValue, themeValue }) => {
      localStorage.setItem(expKey, expValue);
      localStorage.setItem("console.theme", themeValue);
      localStorage.setItem("console.locale", "ko");
    },
    { expKey: EXPERIENCE_KEY, expValue: experience, themeValue: theme },
  );
}

async function setupPayslipMock(
  page: Page,
  {
    experience = "console",
    theme = "light",
    listMode = "populated",
    detailMode = "populated",
    faultClock = false,
  }: {
    experience?: "console";
    theme?: "light" | "dark";
    listMode?: "populated" | "empty" | "loading" | "failed" | "refused";
    detailMode?: "populated" | "failed" | "refused" | "not_found";
    faultClock?: boolean;
  } = {},
) {
  // A sweep sets up again on the same page: the last section's page still sends its late reads (the shell's task count
  // waits for the route), and one landing while these routes are added would reach the new catch-all instead.
  await page.goto("about:blank");
  await page.unrouteAll({ behavior: "ignoreErrors" });
  await setExperience(page, experience, theme);
  if (listMode !== "failed" && (detailMode === "failed" || faultClock)) {
    await installFaultClock(page);
  }
  const fixture = await mockScreen(page, screens[0], listMode === "failed" ? "failed" : "populated");
  const hero = saeonHeroUser();
  const docs = saeonHeroPayslipDocs();
  const baseAccess = screenAccess("/account");

  await mockRoute(page, "post", "/api/v1/auth/token/refresh", { status: 200, json: saeonHeroToken() });
  await mockRoute(page, "get", "/api/v1/users/me", { status: 200, json: hero });
  await mockRoute(page, "get", "/api/v1/access/me", {
    status: 200,
    json: { ...baseAccess, is_ops: false, entries: [] },
  });
  await mockRoute(page, "get", "/api/v1/me/action-inbox", {
    status: 200,
    json: {
      items: [],
      total: 0,
      total_is_exact: true,
      next_cursor: null,
      unavailable: [],
      counts: {
        turn: { total: 0, total_is_exact: true },
        waiting: { total: 0, total_is_exact: true },
        scheduled: { total: 0, total_is_exact: true },
        failures: { total: 0, total_is_exact: true },
      },
      upcoming: [],
      snooze_presets: [],
      has_work: false,
      quick_starts: [],
      as_of: "2026-11-20T00:00:00Z",
      available_filters: [],
    },
  });

  let releaseList!: () => void;
  const heldList = new Promise<void>(resolve => {
    releaseList = resolve;
  });

  await mockRoute(page, "get", "/api/v1/me/inbox-docs", async () => {
    if (listMode === "loading") await heldList;
    if (listMode === "failed") return { status: 503, json: failure("service_unavailable") };
    if (listMode === "refused") return { status: 403, json: failure("forbidden") };
    if (listMode === "empty") return { status: 200, json: { items: [], next_cursor: null } };
    return { status: 200, json: docs };
  });

  await mockRoute(page, "get", "/api/v1/me/inbox-docs/{id}", request => {
    if (detailMode === "failed") return { status: 503, json: failure("service_unavailable") };
    if (detailMode === "refused") return { status: 403, json: failure("forbidden") };
    if (detailMode === "not_found") return { status: 404, json: failure("not_found") };
    const id = new URL(request.url()).pathname.split("/").at(-1);
    const detail = saeonHeroPayslipDetail(id);
    if (!detail) return { status: 404, json: failure("not_found") };
    return { status: 200, json: detail };
  });

  return {
    fixture,
    hero,
    docs,
    releaseList: () => releaseList?.(),
  };
}

for (const theme of ["light", "dark"] as const) {
  test(`Console /payslips renders Saeon hero payslip statement and anchored chrome at 390px ${theme}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    const { fixture, hero } = await setupPayslipMock(page, { experience: "console", theme });
    try {
      await page.goto("/payslips");
      const stmt = page.locator('[data-pattern="phone-statement"]');
      await expect(stmt).toBeVisible();
      await expect(page.locator("html")).toHaveAttribute("data-experience", "console");
      await expect(page.locator("html")).toHaveAttribute("data-theme", theme);

      await expect(stmt).toContainText(fmtMonth("2026-10"));
      await expect(stmt).toContainText(`${t("payslip.payDateLabel")} 11-25`);
      await expect(stmt).toContainText(t("payslip.netPay"));
      await expect(stmt).toContainText(t("payslip.netAmount", { amount: fmtNumber(3_141_755) }));
      await expect(stmt).toContainText(fmtNumber(3_567_000));
      await expect(stmt).toContainText(fmtNumber(425_245));

      await expect(stmt).toContainText(t("payslip.item.basePay"));
      await expect(stmt).toContainText(fmtNumber(3_100_000));
      await expect(stmt).toContainText(t("payslip.item.overtimePay"));
      await expect(stmt).toContainText(t("payslip.item.overtimeHours", { hours: "12" }));
      await expect(stmt).toContainText(fmtNumber(267_000));
      await expect(stmt).toContainText(t("payslip.item.mealAllowance"));
      await expect(stmt).toContainText(t("payslip.item.taxExempt"));
      await expect(stmt).toContainText(fmtNumber(200_000));

      for (const code of [
        "NATIONAL_PENSION",
        "HEALTH_INSURANCE",
        "LONG_TERM_CARE",
        "EMPLOYMENT_INSURANCE",
        "INCOME_TAX",
        "LOCAL_INCOME_TAX",
      ] as const) {
        await expect(stmt).toContainText(t(`payslip.deduction.${code}`));
      }
      await expect(stmt).toContainText(t("payslip.context.days", { days: "22" }));
      await expect(stmt).toContainText(t("payslip.context.workBreakdown", { worked: "18", holiday: "4" }));
      await expect(stmt).toContainText(t("payslip.context.days", { days: "0" }));

      await expect(stmt.getByRole("button", { name: t("payslip.action.savePdf"), exact: true })).toBeVisible();
      await expect(stmt.getByRole("button", { name: t("payslip.action.past"), exact: true })).toBeVisible();

      const bottomBar = shellBottomBar(page);
      await expect(bottomBar).toBeVisible();
      const barBox = await bottomBar.boundingBox();
      expect(barBox).not.toBeNull();
      // Chromium's intersection rectangle can keep the sticky phone bar's fractional
      // offset. Allow half a pixel of rounding and still require the exact rendered edge.
      const ratio = 1 - 0.5 / barBox!.height;
      await expect(bottomBar).toBeInViewport({ ratio });
      expect(Math.round(barBox!.y + barBox!.height)).toBe(844);

      expect(barBox!.x).toBe(0);
      expect(barBox!.width).toBe(390);
      const topBar = page.getByRole("banner");
      await expect(topBar).toContainText(t("shell.title.payslip"));
      await expect(topBar).toContainText(`${hero.employee_name} · ${hero.employee_number}`);
      await expect(topBar.locator("button")).toHaveCount(0);

      const tabs = bottomBar.locator("a");
      await expect(tabs).toHaveCount(5);
      await expect(tabs.nth(0)).toContainText(t("shell.link.home"));
      await expect(tabs.nth(1)).toContainText(t("shell.link.leave"));
      await expect(tabs.nth(2)).toContainText(t("shell.link.payroll"));
      await expect(tabs.nth(2)).toHaveAttribute("aria-current", "page");
      await expect(tabs.nth(3)).toContainText(t("shell.link.certificates"));
      await expect(tabs.nth(4)).toContainText(t("shell.link.profile"));

      await page.evaluate(() => document.fonts.ready);
      await withFullPage(page, () => shot(page, `payslip--390-${theme}`));
      await fits(page, `Console Payslip 390 ${theme}`);
      await expectAxe(page, `Console Payslip 390 ${theme}`);
      expect(fixture.unexpected).toEqual([]);
    } finally {
      fixture.release();
    }
  });
}

test("Console /payslips contains overflow at 320x844 and keeps footer buttons single-line", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 844 });
  const { fixture } = await setupPayslipMock(page, { experience: "console", theme: "light" });
  try {
    await page.goto("/payslips");
    const stmt = page.locator('[data-pattern="phone-statement"]');
    await expect(stmt).toBeVisible();
    await expect(stmt).toContainText(fmtNumber(3_141_755));
    await fits(page, "Console Payslip 320 light");
    const wrappedButtons = await stmt.locator("button").evaluateAll(buttons =>
      buttons
        .filter(btn => {
          const style = getComputedStyle(btn);
          const line = Number.parseFloat(style.lineHeight) || Number.parseFloat(style.fontSize) * 1.4;
          return btn.getBoundingClientRect().height > line * 2.5;
        })
        .map(btn => btn.textContent?.trim()),
    );
    expect(wrappedButtons).toEqual([]);
    expect(fixture.unexpected).toEqual([]);
  } finally {
    fixture.release();
  }
});

test(`Console /payslips labels an employer whose name was never confirmed in the yearly withholding review at 390px`, async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const { fixture, docs } = await setupPayslipMock(page);
  const amounts = { gross_won: 7_654_321, income_tax_won: 345_600, local_income_tax_won: 34_560 };
  const employer = (index: number, company: string | null) => ({
    legal_entity_id: saeonUniverse.entities[index]!.id, company, amounts,
    receipts: [{ document_id: docs.items[index]!.id, month: docs.items[index]!.payslip_meta!.attribution_month!, calculation_version: 1, amounts }],
  });
  const company = saeonUniverse.entities[0]!.name;
  await mockRoute(page, "get", "/api/v1/payroll/payslips/me/annual", {
    status: 200, json: { year: 2026, unresolved_count: 0, employers: [employer(0, company), employer(1, null)] },
  });
  try {
    await page.goto("/payslips");
    await page.getByRole("button", { name: t("payslip.action.past"), exact: true }).click();
    const dialog = page.getByRole("dialog", { name: t("payslip.past.title"), exact: true });
    await dialog.getByRole("button", { name: t("payslip.annual.open"), exact: true }).click();
    await expect(dialog.getByRole("heading", { level: 3 })).toHaveText([company, t("payslip.annual.unnamed")]);
    await expect(dialog).not.toContainText(/null|undefined/);
    // The unnamed employer still reads its own withholding and payslip.
    const unnamed = dialog.locator("section").filter({ has: page.getByRole("heading", { name: t("payslip.annual.unnamed"), exact: true }) });
    await expect(unnamed.getByText(t("payslip.netAmount", { amount: fmtNumber(amounts.income_tax_won) }), { exact: true }).first()).toBeVisible();
    await unnamed.getByText(t("payslip.annual.receipts", { count: "1" }), { exact: true }).click();
    await unnamed.getByRole("button", { name: t("payslip.annual.view"), exact: true }).click();
    await expect(dialog).toBeHidden();
    await expect(page.locator('[data-pattern="phone-statement"]')).toContainText(fmtMonth(docs.items[1]!.payslip_meta!.attribution_month!));
    expect(fixture.unexpected).toEqual([]);
  } finally {
    fixture.release();
  }
});

test("Console /payslips supports period stepping, boundary disable, past payslips dialog, and PDF print trigger", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.addInitScript(() => {
    window.print = () => {
      const target = window.parent as Window & { __payslipPrintText?: string };
      target.__payslipPrintText = document.body?.textContent ?? "";
    };
  });
  const { fixture } = await setupPayslipMock(page, { experience: "console", theme: "light" });
  const sepRow = saeonPayrollRow(saeonUniverse.hero.employeeNumber, saeonUniverse.hero.gradeCode, 6, true);
  const augRow = saeonPayrollRow(saeonUniverse.hero.employeeNumber, saeonUniverse.hero.gradeCode, 0, true);

  try {
    await page.goto("/payslips");
    const stmt = page.locator('[data-pattern="phone-statement"]');
    const prevBtn = stmt.getByRole("button", { name: t("attendanceRecords.toolbar.prevMonth"), exact: true });
    const nextBtn = stmt.getByRole("button", { name: t("attendanceRecords.toolbar.nextMonth"), exact: true });

    await expect(stmt).toContainText(fmtMonth("2026-10"));
    await expect(nextBtn).toBeDisabled();
    await expect(prevBtn).toBeEnabled();

    await prevBtn.click();
    await expect(stmt).toContainText(fmtMonth("2026-09"));
    await expect(stmt).toContainText(t("payslip.netAmount", { amount: fmtNumber(sepRow.netPay) }));
    await expect(nextBtn).toBeEnabled();
    await expect(prevBtn).toBeEnabled();

    await prevBtn.click();
    await expect(stmt).toContainText(fmtMonth("2026-08"));
    await expect(stmt).toContainText(t("payslip.netAmount", { amount: fmtNumber(augRow.netPay) }));
    await expect(prevBtn).toBeDisabled();
    await expect(nextBtn).toBeEnabled();

    const pastTrigger = stmt.getByRole("button", { name: t("payslip.action.past"), exact: true });
    await pastTrigger.click();
    const dialog = page.getByRole("dialog", { name: t("payslip.past.title"), exact: true });
    await expect(dialog).toBeVisible();
    await expect(dialog).toContainText(fmtMonth("2026-10"));
    await expect(dialog).toContainText(fmtMonth("2026-09"));
    await expect(dialog).toContainText(fmtMonth("2026-08"));

    await page.keyboard.press("Escape");
    await expect(dialog).toBeHidden();
    await expect(pastTrigger).toBeFocused();

    await pastTrigger.click();
    await expect(dialog).toBeVisible();
    await dialog.getByRole("button", { name: new RegExp(fmtMonth("2026-10")) }).click();
    await expect(dialog).toBeHidden();
    await expect(pastTrigger).toBeFocused();
    await expect(stmt).toContainText(t("payslip.netAmount", { amount: fmtNumber(3_141_755) }));

    await stmt.getByRole("button", { name: t("payslip.action.savePdf"), exact: true }).click();
    await expect
      .poll(() =>
        page.evaluate(() => (window as Window & { __payslipPrintText?: string }).__payslipPrintText ?? ""),
      )
      .toContain(fmtNumber(3_141_755));
    const printed = await page.evaluate(
      () => (window as Window & { __payslipPrintText?: string }).__payslipPrintText ?? "",
    );
    expect(printed).toContain(t("payslip.earnings"));
    expect(printed).toContain(t("payslip.deductions"));
    expect(fixture.unexpected).toEqual([]);
  } finally {
    fixture.release();
  }
});

test("Console /payslips state sweep: loading, empty, monthEmpty, failed (503 + retry), refused (403), and detail 404/403", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });

  // 1. loading -> populated
  {
    const ctx = await setupPayslipMock(page, { listMode: "loading" });
    try {
      await page.goto("/payslips");
      await expect(page.locator('[aria-busy="true"]').first()).toBeVisible();
      ctx.releaseList();
      await expect(page.locator('[data-pattern="phone-statement"]')).toContainText(fmtNumber(3_141_755));
      expect(ctx.fixture.unexpected).toEqual([]);
    } finally {
      ctx.fixture.release();
    }
  }

  // 2. empty list
  {
    const ctx = await setupPayslipMock(page, { listMode: "empty" });
    try {
      await page.goto("/payslips");
      await expect(page.getByRole("heading", { name: t("payslip.empty.title"), exact: true })).toBeVisible();
      await fits(page, "Console Payslip 390 empty");
      await expectAxe(page, "Console Payslip 390 empty");
      expect(ctx.fixture.unexpected).toEqual([]);
    } finally {
      ctx.fixture.release();
    }
  }

  // 3. monthEmpty -> open latest payslip
  {
    const ctx = await setupPayslipMock(page);
    try {
      await page.goto("/payslips?month=2026-07");
      await expect(
        page.getByRole("heading", { name: t("payslip.monthEmpty.title", { month: fmtMonth("2026-07") }), exact: true }),
      ).toBeVisible();
      await page.getByRole("button", { name: t("payslip.monthEmpty.latest"), exact: true }).click();
      await expect(page.locator('[data-pattern="phone-statement"]')).toContainText(fmtNumber(3_141_755));
      expect(ctx.fixture.unexpected).toEqual([]);
    } finally {
      ctx.fixture.release();
    }
  }

  // 4. list failed 503 + retry recovery
  {
    const ctx = await setupPayslipMock(page, { listMode: "failed" });
    let recover = false;
    await mockRoute(page, "get", "/api/v1/me/inbox-docs", () =>
      recover ? { status: 200, json: ctx.docs } : { status: 503, json: failure("service_unavailable") },
    );
    try {
      await page.goto("/payslips");
      await expect(page.getByRole("heading", { name: t("common.loadFailed.title"), exact: true })).toBeVisible();
      recover = true;
      await page.getByRole("button", { name: t("common.retry"), exact: true }).click();
      await expect(page.locator('[data-pattern="phone-statement"]')).toContainText(fmtNumber(3_141_755));
      expect(ctx.fixture.unexpected).toEqual([]);
    } finally {
      ctx.fixture.release();
    }
  }

  // 5. list refused 403
  {
    const ctx = await setupPayslipMock(page, { listMode: "refused" });
    try {
      await page.goto("/payslips");
      await expect(page.getByRole("region", { name: t("common.denied.title.plain"), exact: true })).toBeVisible();
      expect(ctx.fixture.unexpected).toEqual([]);
    } finally {
      ctx.fixture.release();
    }
  }

  // 6. detail 404 & 403 keep period/past-payslips controls mounted
  {
    const ctx404 = await setupPayslipMock(page, { detailMode: "not_found" });
    try {
      await page.goto("/payslips");
      await expect(page.getByRole("heading", { name: t("common.read.notFound.title"), exact: true })).toBeVisible();
      await expect(page.getByRole("button", { name: t("payslip.action.past"), exact: true })).toBeEnabled();
      await expect(page.getByRole("button", { name: t("payslip.action.savePdf"), exact: true })).toBeDisabled();
      expect(ctx404.fixture.unexpected).toEqual([]);
    } finally {
      ctx404.fixture.release();
    }

    const ctx403 = await setupPayslipMock(page, { detailMode: "refused" });
    try {
      await page.goto("/payslips");
      await expect(page.getByRole("heading", { name: t("common.denied.panel"), exact: true })).toBeVisible();
      await expect(page.getByRole("button", { name: t("payslip.action.past"), exact: true })).toBeEnabled();
      expect(ctx403.fixture.unexpected).toEqual([]);
    } finally {
      ctx403.fixture.release();
    }
  }
});

test(`Console /payslips preserves active period pay_date, disables PDF export, and keeps compact hero & visible actions on pending and 503 failure at 390px`, async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const ctx = await setupPayslipMock(page, { experience: "console", theme: "light", faultClock: true });
  const sepId = "00000000-0000-4000-8950-000000002009";
  const sepRow = saeonPayrollRow(saeonUniverse.hero.employeeNumber, saeonUniverse.hero.gradeCode, 6, true);
  let releaseSep!: () => void;
  let holdFirstSep = true;
  const heldSep = new Promise<void>(resolve => {
    releaseSep = resolve;
  });
  let sepMode: "failed" | "populated" = "failed";

  await mockRoute(page, "get", "/api/v1/me/inbox-docs/{id}", async request => {
    const id = new URL(request.url()).pathname.split("/").at(-1);
    if (id === sepId) {
      if (holdFirstSep) {
        holdFirstSep = false;
        await heldSep;
      }
      if (sepMode === "failed") return { status: 503, json: failure("service_unavailable") };
    }
    const detail = saeonHeroPayslipDetail(id);
    return detail ? { status: 200, json: detail } : { status: 404, json: failure("not_found") };
  });

  try {
    await page.goto("/payslips");
    const stmt = page.locator('[data-pattern="phone-statement"]');
    const hero = stmt.locator('[class*="hero"]').first();
    const savePdf = stmt.getByRole("button", { name: t("payslip.action.savePdf"), exact: true });
    const pastBtn = stmt.getByRole("button", { name: t("payslip.action.past"), exact: true });
    const prevBtn = stmt.getByRole("button", { name: t("attendanceRecords.toolbar.prevMonth"), exact: true });

    await expect(stmt).toContainText(fmtMonth("2026-10"));
    await expect(stmt).toContainText(`${t("payslip.payDateLabel")} 11-25`);
    await expect(stmt).toContainText(fmtNumber(3_141_755));
    await expect(savePdf).toBeEnabled();

    await prevBtn.click();

    await expect(stmt).toContainText(fmtMonth("2026-09"));
    await expect(stmt).toContainText(`${t("payslip.payDateLabel")} 10-23`);
    await expect(stmt).not.toContainText("11-25");
    await expect(stmt).not.toContainText(fmtNumber(3_141_755));
    await expect(savePdf).toBeDisabled();

    // Wait >200ms so Skeleton's 200ms fade-in completes and verify compact hero + visible action buttons.
    const skeleton = hero.locator('[role="status"]');
    await expect(skeleton).toBeVisible();
    await expect(hero.locator('[data-bone="short"]')).toBeVisible();
    await expect(hero.locator('[data-bone="title"]')).toBeVisible();
    await expect(stmt.locator('[data-read-layout="record"]')).toHaveCount(0);

    const bottomBoundary = await shellBottomBar(page).boundingBox();
    expect(bottomBoundary).not.toBeNull();

    const loadingHeroBox = await hero.boundingBox();
    const loadingSaveBox = await savePdf.boundingBox();
    const loadingPastBox = await pastBtn.boundingBox();
    expect(loadingHeroBox).not.toBeNull();
    expect(loadingSaveBox).not.toBeNull();
    expect(loadingPastBox).not.toBeNull();
    expect(loadingHeroBox!.height).toBeLessThan(160);
    expect(loadingSaveBox!.y).toBeGreaterThanOrEqual(0);
    expect(loadingPastBox!.y).toBeGreaterThanOrEqual(0);
    expect(loadingSaveBox!.y + loadingSaveBox!.height).toBeLessThanOrEqual(bottomBoundary!.y);
    expect(loadingPastBox!.y + loadingPastBox!.height).toBeLessThanOrEqual(bottomBoundary!.y);

    releaseSep();
    await expect(stmt.getByRole("heading", { name: t("common.loadFailed.title"), exact: true })).toBeVisible();
    await expect(stmt.getByRole("button", { name: t("common.retry"), exact: true })).toBeVisible();
    await expect(stmt.locator('[data-read-layout="record"]')).toHaveCount(0);
    await expect(stmt).toContainText(`${t("payslip.payDateLabel")} 10-23`);
    await expect(stmt).not.toContainText("11-25");
    await expect(stmt).not.toContainText(fmtNumber(3_141_755));
    await expect(savePdf).toBeDisabled();

    const failedHeroBox = await hero.boundingBox();
    const failedSaveBox = await savePdf.boundingBox();
    const failedPastBox = await pastBtn.boundingBox();
    expect(failedHeroBox).not.toBeNull();
    expect(failedSaveBox).not.toBeNull();
    expect(failedPastBox).not.toBeNull();
    expect(failedHeroBox!.height).toBeLessThan(340);
    expect(failedSaveBox!.y + failedSaveBox!.height).toBeLessThanOrEqual(bottomBoundary!.y);
    expect(failedPastBox!.y + failedPastBox!.height).toBeLessThanOrEqual(bottomBoundary!.y);

    sepMode = "populated";
    await stmt.getByRole("button", { name: t("common.retry"), exact: true }).click();
    await expect(stmt).toContainText(fmtNumber(sepRow.netPay));
    await expect(savePdf).toBeEnabled();
    expect(ctx.fixture.unexpected).toEqual([]);
  } finally {
    releaseSep?.();
    ctx.fixture.release();
  }
});

test("Console /payslips preserves cached statement, ledgers, and enabled PDF save when SSE refetch fails with 503 (stale)", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const ctx = await setupPayslipMock(page, { experience: "console", theme: "light", faultClock: true });

  await page.addInitScript(() => {
    const prevFetch = window.fetch;
    let pushFrame: ((chunk: string) => void) | null = null;
    (window as Window & { __emitPayslipSse?: (frame: string) => void }).__emitPayslipSse = frame => {
      pushFrame?.(frame);
    };
    window.fetch = (input, init) => {
      const request = input instanceof Request ? input : new Request(input, init);
      if (new URL(request.url).pathname !== "/api/v1/events") return prevFetch(input, init);
      return Promise.resolve(
        new Response(
          new ReadableStream({
            start(controller) {
              const enc = new TextEncoder();
              pushFrame = chunk => controller.enqueue(enc.encode(chunk));
              pushFrame(": heartbeat\n\n");
              request.signal.addEventListener(
                "abort",
                () => {
                  pushFrame = null;
                  controller.close();
                },
                { once: true },
              );
            },
          }),
          { headers: { "content-type": "text/event-stream" } },
        ),
      );
    };
  });

  let failDetailRefetch = false;
  await mockRoute(page, "get", "/api/v1/me/inbox-docs/{id}", request => {
    if (failDetailRefetch) return { status: 503, json: failure("service_unavailable") };
    const id = new URL(request.url()).pathname.split("/").at(-1);
    const detail = saeonHeroPayslipDetail(id);
    return detail ? { status: 200, json: detail } : { status: 404, json: failure("not_found") };
  });

  try {
    await page.goto("/payslips");
    const container = page.locator('[data-pattern="phone-statement"]');
    const saveBtn = container.getByRole("button", { name: t("payslip.action.savePdf"), exact: true });

    await expect(container).toContainText(fmtNumber(3_141_755));
    await expect(container).toContainText(t("payslip.item.basePay"));
    await expect(container).toContainText(fmtNumber(3_100_000));
    await expect(container).toContainText(t("payslip.deduction.NATIONAL_PENSION"));
    await expect(saveBtn).toBeEnabled();

    // Trigger background detail refetch via SSE change frame and fail with 503.
    failDetailRefetch = true;
    await page.evaluate(() => {
      const emit = (window as Window & { __emitPayslipSse?: (frame: string) => void }).__emitPayslipSse;
      emit?.('event: change\ndata: {"type":"tenant","id":null,"at":"2026-11-22T00:00:00Z"}\n\n');
    });

    await expect(container).toContainText(t("common.read.stale"));
    await expect(container).toContainText(fmtNumber(3_141_755));
    await expect(container).toContainText(t("payslip.item.basePay"));
    await expect(container).toContainText(fmtNumber(3_100_000));
    await expect(container).toContainText(t("payslip.deduction.NATIONAL_PENSION"));
    await expect(container).toContainText(fmtNumber(425_245));
    await expect(container).not.toContainText(t("payslip.detail.unavailable"));
    await expect(saveBtn).toBeEnabled();

    expect(ctx.fixture.unexpected).toEqual([]);
  } finally {
    ctx.fixture.release();
  }
});

const desk = (page: Page) => page.locator('[data-pattern="register-totals"]');
const rowPdf = (page: Page, month: string, payDate: string) =>
  deskRow(page, month).getByRole("button", { name: `${t("payslip.desk.savePdf", { month: fmtMonth(month) })} · ${payDate}`, exact: true });
/** Collects what would reach paper in place of the print dialog. */
async function collectPrints(page: Page) {
  await page.addInitScript(() => {
    window.print = () => {
      const target = window.parent as Window & { __printed?: string[] };
      (target.__printed ??= []).push(document.body?.textContent ?? "");
    };
  });
  return () => page.evaluate(() => (window as Window & { __printed?: string[] }).__printed ?? []);
}
const deskRow = (page: Page, month: string) => desk(page).locator("tbody tr").filter({ has: page.getByText(fmtMonth(month), { exact: true }) });

for (const width of [1440, 1280, 1024]) for (const theme of ["light", "dark"] as const) {
  test(`Console /payslips shows the year's payslips over the chosen one at ${width}px ${theme}`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const { fixture } = await setupPayslipMock(page, { theme });
    try {
      await page.goto("/payslips");
      const view = desk(page);
      await expect(view.getByRole("grid").locator("tbody tr")).toHaveCount(3);
      await expect(deskRow(page, "2026-10")).toHaveAttribute("aria-selected", "true");
      for (const text of [fmtNumber(3_567_000), fmtNumber(425_245), fmtNumber(3_141_755), t("payslip.context.days", { days: "22" }), t("payslip.desk.paidIssued", { date: "11-25" })]) {
        await expect(deskRow(page, "2026-10")).toContainText(text);
      }
      // The year's totals are the three payslips added up.
      const rows = [12, 6, 0].map(hours => saeonPayrollRow(saeonUniverse.hero.employeeNumber, saeonUniverse.hero.gradeCode, hours, true));
      const sum = (pick: (row: (typeof rows)[number]) => number) => fmtNumber(rows.reduce((total, row) => total + pick(row), 0));
      const foot = view.locator("tfoot").first();
      for (const text of [sum(row => row.grossPay), sum(row => row.totalDeductions), sum(row => row.netPay), t("payslip.context.days", { days: "66" }), fmtMinutes(18 * 60), t("payslip.desk.issuedCount", { count: 3 })]) {
        await expect(foot).toContainText(text);
      }
      // No figure is cut short, at any desktop width.
      expect(await view.locator("table").first().locator('[data-type="money"], [data-type="num"], [data-type="duration"]')
        .evaluateAll(cells => cells.filter(cell => cell.scrollWidth > cell.clientWidth + 1).map(cell => cell.textContent))).toEqual([]);
      for (const code of ["NATIONAL_PENSION", "HEALTH_INSURANCE", "LONG_TERM_CARE", "EMPLOYMENT_INSURANCE", "INCOME_TAX", "LOCAL_INCOME_TAX"] as const) {
        await expect(view).toContainText(t(`payslip.deduction.${code}`));
      }
      await expect(view.getByRole("link", { name: t("payslip.desk.attendance", { month: fmtMonth("2026-10", "name") }), exact: true })).toHaveAttribute("href", "/me/attendance?month=2026-10");
      await page.evaluate(() => document.fonts.ready);
      await withFullPage(page, () => shot(page, `payslip-desk--${width}-${theme}`));
      await fits(page, `Console Payslip desk ${width} ${theme}`);
      await expectAxe(page, `Console Payslip desk ${width} ${theme}`);
      expect(fixture.unexpected).toEqual([]);
    } finally {
      fixture.release();
    }
  });
}

test("Console /payslips on a desktop opens a row, and a row's PDF saves that month's payslip once", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const printed = await collectPrints(page);
  const { fixture } = await setupPayslipMock(page);
  const net = (hours: number) => saeonPayrollRow(saeonUniverse.hero.employeeNumber, saeonUniverse.hero.gradeCode, hours, true).netPay;
  try {
    await page.goto("/payslips");
    await deskRow(page, "2026-09").click();
    await expect(deskRow(page, "2026-09")).toHaveAttribute("aria-selected", "true");
    await expect(desk(page).getByRole("heading", { name: t("payslip.desk.preview", { month: fmtMonth("2026-09") }), exact: true })).toBeVisible();
    await expect(desk(page).locator("dl").first()).toContainText(t("payslip.netAmount", { amount: fmtNumber(net(6)) }));
    expect(await printed()).toEqual([]);

    await rowPdf(page, "2026-08", "09-25").click();
    await expect.poll(async () => (await printed()).length).toBe(1);
    expect((await printed())[0]).toContain(fmtNumber(net(0)));
    await expect(deskRow(page, "2026-08")).toHaveAttribute("aria-selected", "true");

    // Coming back to that month later prints nothing more.
    await deskRow(page, "2026-10").click();
    await deskRow(page, "2026-08").click();
    await expect(deskRow(page, "2026-08")).toHaveAttribute("aria-selected", "true");
    await expect(desk(page)).toContainText(t("payslip.netAmount", { amount: fmtNumber(net(0)) }));
    expect(await printed()).toHaveLength(1);
    expect(fixture.unexpected).toEqual([]);
  } finally {
    fixture.release();
  }
});

test("Console /payslips on a desktop prints nothing for a payslip its reader has left", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const printed = await collectPrints(page);
  const { fixture, docs } = await setupPayslipMock(page);
  const august = docs.items[2]!.id;
  let release!: () => void;
  const held = new Promise<void>(resolve => { release = resolve; });
  await mockRoute(page, "get", "/api/v1/me/inbox-docs/{id}", async request => {
    const id = new URL(request.url()).pathname.split("/").at(-1);
    if (id === august) await held;
    return { status: 200, json: saeonHeroPayslipDetail(id)! };
  });
  const save = desk(page).getByRole("button", { name: t("payslip.desk.savePdf", { month: fmtMonth("2026-08", "name") }), exact: true });
  try {
    await page.goto("/payslips");
    await expect(desk(page)).toContainText(t("payslip.deduction.NATIONAL_PENSION"));
    await rowPdf(page, "2026-08", "09-25").click();
    await expect(deskRow(page, "2026-08")).toHaveAttribute("aria-selected", "true");
    await expect(save).toBeDisabled();
    await page.goBack();
    await expect(deskRow(page, "2026-10")).toHaveAttribute("aria-selected", "true");
    release();
    await page.goForward();
    await expect(deskRow(page, "2026-08")).toHaveAttribute("aria-selected", "true");
    await expect(save).toBeEnabled();
    expect(await printed()).toEqual([]);
    expect(fixture.unexpected).toEqual([]);
  } finally {
    release();
    fixture.release();
  }
});

test("Console /payslips on a desktop says why a PDF was not saved, and saves it on the next try", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const printed = await collectPrints(page);
  const { fixture, docs } = await setupPayslipMock(page);
  const [, september, august] = docs.items.map(item => item.id);
  let down = true;
  await mockRoute(page, "get", "/api/v1/me/inbox-docs/{id}", request => {
    const id = new URL(request.url()).pathname.split("/").at(-1);
    const detail = saeonHeroPayslipDetail(id)!;
    // A wait too long to be sat out: the reason shows at once instead of after two more tries of random length.
    if (id === august && down) return { status: 503, json: failure("service_unavailable"), headers: { "retry-after": String(Math.ceil(MAX_RETRY_AFTER_MS / 1000) + 1) } };
    // Items that do not add up to the stated gross.
    if (id === september) return { status: 200, json: { ...detail, payload: { ...(detail.payload as object), earning_items: [{ code: "BASE", amount_won: 1 }] } } };
    return { status: 200, json: detail };
  });
  try {
    await page.goto("/payslips");
    await rowPdf(page, "2026-08", "09-25").click();
    const notSaved = desk(page).getByRole("alert").filter({ hasText: t("payslip.desk.unsaved") });
    await expect(notSaved).toBeVisible();
    down = false;
    await rowPdf(page, "2026-08", "09-25").click();
    await expect.poll(async () => (await printed()).length).toBe(1);
    const alert = desk(page).getByRole("alert");
    await expect(alert).toHaveCount(0);

    await rowPdf(page, "2026-09", "10-23").click();
    await expect(alert).toContainText(t("payslip.desk.unsavedItems"));
    await expectAxe(page, "Console Payslip desk PDF not saved");
    await deskRow(page, "2026-10").click();
    await expect(alert).toHaveCount(0);
    expect(await printed()).toHaveLength(1);
    expect(fixture.unexpected).toEqual([]);
  } finally {
    fixture.release();
  }
});

test("Console /payslips on a desktop hides every amount, and keeps them hidden after a reload", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { fixture } = await setupPayslipMock(page);
  const amounts = { gross_won: 7_654_321, income_tax_won: 345_600, local_income_tax_won: 34_560 };
  await mockRoute(page, "get", "/api/v1/payroll/payslips/me/annual", { status: 200, json: { year: 2026, unresolved_count: 0, employers: [
    { legal_entity_id: saeonUniverse.entities[0]!.id, company: saeonUniverse.entities[0]!.name, amounts, receipts: [] },
  ] } });
  try {
    await page.goto("/payslips");
    await expect(desk(page)).toContainText(fmtNumber(3_141_755));
    await page.getByRole("checkbox", { name: t("payslip.desk.hide"), exact: true }).check();
    for (const reload of [false, true]) {
      if (reload) await page.reload();
      await expect(desk(page)).toContainText(t("payslip.deduction.NATIONAL_PENSION"));
      // Nothing machine-readable keeps a figure either.
      const html = await desk(page).evaluate(node => node.outerHTML);
      expect(html).not.toMatch(/\d,\d{3}/);
      expect(html).not.toContain("<data");
    }
    await page.getByRole("button", { name: t("payslip.desk.annual"), exact: true }).click();
    const dialog = page.getByRole("dialog", { name: t("payslip.desk.annual"), exact: true });
    await expect(dialog).toContainText(t("payslip.deduction.INCOME_TAX"));
    await expect(dialog).not.toContainText(/\d,\d{3}/);
    await dialog.getByRole("button", { name: t("payslip.past.close"), exact: true }).click();

    // A narrow window keeps the choice, and offers the way back.
    await page.setViewportSize({ width: 1000, height: 900 });
    const statement = page.locator('[data-pattern="phone-statement"]');
    await expect(statement).toContainText(t("payslip.deduction.NATIONAL_PENSION"));
    expect(await statement.evaluate(node => node.outerHTML)).not.toMatch(/\d,\d{3}|<data/);
    await statement.getByRole("button", { name: t("payslip.action.past"), exact: true }).click();
    const past = page.getByRole("dialog", { name: t("payslip.past.title"), exact: true });
    await expect(past).toContainText(fmtMonth("2026-08"));
    await expect(past).not.toContainText(/\d,\d{3}/);
    await past.getByRole("button", { name: t("payslip.past.close"), exact: true }).click();
    const show = statement.getByRole("button", { name: t("payslip.desk.show"), exact: true });
    await show.click();
    await expect(statement).toContainText(fmtNumber(3_141_755));
    await expect(show).toHaveCount(0);
    expect(fixture.unexpected).toEqual([]);
  } finally {
    fixture.release();
  }
});

test("Console /payslips on a desktop steps to the nearest year with payslips and reads a year's tax withheld", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { fixture, docs } = await setupPayslipMock(page);
  const older = { ...docs.items[2]!, id: "00000000-0000-4000-8950-000000001912", created_at: "2025-01-25T00:00:00Z",
    payslip_meta: { ...docs.items[2]!.payslip_meta!, attribution_month: "2024-12", period_start: "2024-12-01", period_end: "2024-12-31", pay_date: "2025-01-25" } };
  await mockRoute(page, "get", "/api/v1/me/inbox-docs", { status: 200, json: { ...docs, items: [...docs.items, older] } });
  const amounts = { gross_won: 7_654_321, income_tax_won: 345_600, local_income_tax_won: 34_560 };
  await mockRoute(page, "get", "/api/v1/payroll/payslips/me/annual", { status: 200, json: { year: 2026, unresolved_count: 0, employers: [
    { legal_entity_id: saeonUniverse.entities[0]!.id, company: saeonUniverse.entities[0]!.name, amounts, receipts: [{ document_id: docs.items[1]!.id, month: "2026-09", calculation_version: 1, amounts }] },
  ] } });
  try {
    await page.goto("/payslips");
    await page.getByRole("button", { name: t("payslip.desk.annual"), exact: true }).click();
    const dialog = page.getByRole("dialog", { name: t("payslip.desk.annual"), exact: true });
    await expect(dialog).toContainText(t("payslip.netAmount", { amount: fmtNumber(amounts.income_tax_won) }));
    await dialog.getByText(t("payslip.annual.receipts", { count: "1" }), { exact: true }).click();
    await dialog.getByRole("button", { name: t("payslip.annual.view"), exact: true }).click();
    await expect(dialog).toBeHidden();
    await expect(deskRow(page, "2026-09")).toHaveAttribute("aria-selected", "true");

    const year = desk(page).getByRole("group", { name: t("payslip.annual.year"), exact: true });
    await expect(year.getByRole("button").last()).toBeDisabled();
    await year.getByRole("button").first().click();
    await expect(deskRow(page, "2024-12")).toHaveAttribute("aria-selected", "true");
    await expect(year).toContainText("2024");
    await expect(year.getByRole("button").first()).toBeDisabled();
    expect(fixture.unexpected).toEqual([]);
  } finally {
    fixture.release();
  }
});

test("Console /payslips on a desktop totals no year whose payslips are not all in the list", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { fixture, docs } = await setupPayslipMock(page);
  await mockRoute(page, "get", "/api/v1/me/inbox-docs", { status: 200, json: { ...docs, next_cursor: "older" } });
  try {
    await page.goto("/payslips");
    await expect(deskRow(page, "2026-08")).toBeVisible();
    const foot = desk(page).locator("tfoot").first();
    await expect(foot).toContainText("—");
    await expect(foot).not.toContainText(/\d,\d{3}/);
    await expect(foot).not.toContainText(t("payslip.desk.issuedCount", { count: 3 }));
    expect(fixture.unexpected).toEqual([]);
  } finally {
    fixture.release();
  }
});

test("Console /payslips on a desktop keeps the year readable when one payslip's breakdown fails or its month has none", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { fixture } = await setupPayslipMock(page, { detailMode: "failed" });
  try {
    await page.goto("/payslips");
    await expect(desk(page).getByRole("heading", { name: t("common.loadFailed.title"), exact: true })).toBeVisible({ timeout: 20_000 });
    await expect(deskRow(page, "2026-10")).toContainText(fmtNumber(3_141_755));
    await expect(desk(page).getByRole("button", { name: t("payslip.desk.savePdf", { month: fmtMonth("2026-10", "name") }), exact: true })).toBeDisabled();

    await page.goto("/payslips?month=2026-07");
    await expect(desk(page).getByRole("heading", { name: t("payslip.monthEmpty.title", { month: fmtMonth("2026-07") }), exact: true })).toBeVisible();
    await expect(deskRow(page, "2026-08")).toBeVisible();
    await desk(page).getByRole("button", { name: t("payslip.monthEmpty.latest"), exact: true }).click();
    await expect(deskRow(page, "2026-10")).toHaveAttribute("aria-selected", "true");
    expect(fixture.unexpected).toEqual([]);
  } finally {
    fixture.release();
  }
});

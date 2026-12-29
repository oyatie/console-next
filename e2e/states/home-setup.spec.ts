// SPDX-License-Identifier: LicenseRef-Proprietary
import { mockNavigate } from "../mock/navigation";
import { expect, test, type Page, type Response } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { expectAxe, fits } from "../a11y";
import { clearShifts, expectStable, recordShifts } from "../stability";
import { checklist as operatingChecklist, failure, id, inbox, LONG_NAME, screenAccess, user } from "../mock/fixtures";
import { mockRoute } from "../mock/route";
import { mockScreen } from "../mock/screen";
import { previewData } from "../mock/onboarding";
import { homeSetupCases, homeSetupChecklist, homeSetupScreen } from "./home-setup";

test.beforeAll(() => loadCatalog("ko"));
for (const { state, registry } of homeSetupCases) for (const width of [1440, 390]) {
  test(`home setup: ${state} at ${width}px @ui-state`, async ({ page }, info) => {
    info.annotations.push({ type: "registry", description: registry });
    await page.setViewportSize({ width, height: 900 });
    const fixture = await mockScreen(page, homeSetupScreen, ["loading", "failed", "refused"].includes(state) ? state as "loading" | "failed" | "refused" : "empty");
    const checklist = homeSetupChecklist(state);
    await mockRoute(page, "get", "/api/v1/onboarding/checklist", { status: 200, json: checklist });
    await mockRoute(page, "get", "/api/v1/org-structure", { status: 200, json: { tenant_name: state === "long" ? LONG_NAME : "검증법인", phase: "SETUP", unplaced: [], entities: [] } });
    if (!["loading", "failed", "refused"].includes(state)) {
      await mockRoute(page, "get", "/api/v1/me/action-inbox", { status: 200, json: { ...inbox(0), setup: checklist } });
    }
    const preview = previewData("ready");
    const blockers = [
      { code: "no_legal_entity", remedy: "create_legal_entity", records: [] },
      { code: "no_workplace", remedy: "create_workplace", records: [] },
      { code: "terms_not_accepted", remedy: "accept_terms", records: [] },
      { code: "no_department", remedy: "add_department", records: [] },
      { code: "no_access_admin", remedy: "grant_access_admin", records: [] },
      { code: "no_org_change_approver", remedy: "invite_executive", records: [] },
      { code: "company_names_to_map", remedy: "map_company_names", records: [] },
    ];
    let previewReads = 0;
    await mockRoute(page, "get", "/api/v1/onboarding/go-live/preview", () => {
      previewReads++;
      return state === "preview-refused" ? { status: 403, json: failure("forbidden") } : { status: 200, json: { ...preview, blockers: blockers.slice(0, state === "blocked-7" ? 7 : state === "ready" ? 0 : 3) } };
    });
    const errors: string[] = [];
    page.on("pageerror", error => errors.push(error.message));
    try {
      await page.goto("/");
      const main = page.getByRole("main");
      const rail = main.getByRole("region", { name: t("setup.title"), exact: true });
      if (state === "loading") {
        await expect(main.locator('[aria-busy="true"]').last()).toBeVisible({ timeout: 20_000 });
        await expect(rail).toHaveCount(0);
      } else if (state === "failed") {
        await expect(main.getByText("불러오지 못했습니다", { exact: true }).first()).toBeVisible();
        await expect(main.getByRole("button", { name: "다시 불러오기", exact: true }).first()).toBeVisible();
        await expect(main.getByText(failure("service_unavailable").error.operation_id!, { exact: true }).first()).toBeVisible();
        await expect(rail).toHaveCount(0);
      } else if (state === "refused") {
        await expect(main.getByRole("region", { name: "이 화면에 접근 권한이 없습니다" })).toBeVisible();
        await expect(rail).toHaveCount(0);
      } else {
        await expect(rail).toBeVisible({ timeout: 20_000 });
        // One table in the server's order: each row names its area (the board's 구분 column, no repeated group heads),
        // its state, and who does it; only an unfinished step this viewer cannot do asks for a permission.
        await expect(rail.getByRole("heading", { level: 3 })).toHaveCount(0);
        const rows = rail.locator("[data-step]");
        await expect(rows).toHaveCount(checklist.steps.length);
        for (const [index, step] of checklist.steps.entries()) {
          const permission = t(`setup.permission.${step.needs}` as Parameters<typeof t>[0]);
          await expect(rows.nth(index)).toContainText(t(`setup.step.${step.key}` as Parameters<typeof t>[0]));
          await expect(rows.nth(index).locator("td").nth(1)).toHaveText(t(`setup.group.${step.group}`));
          await expect(rows.nth(index).locator("[data-step-state]")).toBeVisible();
          // A phone card leaves the owner to the step's pane; the desk row shows it.
          if (width === 1440) await expect(rows.nth(index).locator("[data-step-owner]")).toBeVisible();
          await expect(rows.nth(index).locator("[data-step-owner]")).toContainText(permission);
          const finished = step.state === "done" || step.state === "attention";
          if (!step.can_act && !finished) await expect(rows.nth(index)).toContainText(t("setup.permissionNeeded", { permission }));
          else await expect(rows.nth(index)).not.toContainText(t("setup.permissionNeeded", { permission }));
        }
        const progress = rail.getByRole("progressbar", { name: t("setup.title"), exact: true });
        await expect(progress).toHaveAttribute("aria-valuenow", String(checklist.done));
        await expect(progress).toHaveAttribute("aria-valuemax", String(checklist.total));
        await expect(main.locator("progress")).toHaveCount(0);
        const golive = checklist.steps.at(-1)!;
        const blockedCurrent = golive.state === "blocked" && checklist.steps.slice(0, -1).every(s => s.state === "done");
        const current = checklist.steps.find(s => s.state !== "done" && s.state !== "attention");
        await expect(rail.locator('[data-step][aria-current="step"]')).toHaveCount(current ? 1 : 0);
        const waits = current?.state === "blocked" && ["create_legal_entity", "create_workplace"].includes(current.remedy ?? "");
        await expect(rail.locator(".btn--primary")).toHaveCount(current?.can_act && current.key !== "approval" && !waits ? 1 : 0);
        // The open step's pane carries its basis, its other ways and, for go-live, what still holds it.
        const pane = page.getByRole("complementary", { name: t("setup.pane.label"), exact: true });
        // A phone shows the pane in place of the steps, so there the steps come first and the pane waits to be picked.
        if (width === 390) await expect(pane).toHaveCount(0);
        // On the desk it opens on the first unfinished step this viewer can do, else the current one.
        else if (current) {
          const mine = checklist.steps.find(s => s.state !== "done" && s.state !== "attention" && s.can_act) ?? current;
          await expect(pane.getByRole("heading", { name: t(`setup.step.${mine.key}` as Parameters<typeof t>[0]), exact: true })).toBeVisible();
        }
        // A blocked go-live never draws a disabled start: its row opens the preview, where each blocker is fixed.
        if (blockedCurrent && golive.can_act) await expect(rows.last().getByRole("link", { name: t("setup.action.golive"), exact: true })).toHaveAttribute("href", "/setup/go-live");
        await expect(main.locator('[aria-disabled="true"]')).toHaveCount(0);
        if ((state === "blocked-3" || state === "blocked-7") && width === 1440) {
          await expect(pane.locator("[data-setup-blocker]")).toHaveCount(state === "blocked-7" ? 5 : 3);
          if (state === "blocked-7") await expect(pane.getByRole("link", { name: "2건 더 보기" })).toHaveAttribute("href", "/setup/go-live");
        }
        if (state === "preview-unavailable" || state === "ready") expect(previewReads).toBe(0);
        if (state === "preview-refused") {
          await expect.poll(() => previewReads).toBeGreaterThan(0);
          await expect(main.locator("[data-setup-blocker]")).toHaveCount(0);
          await expect(main.getByRole("alert")).toHaveCount(0);
          await expect(rail).toContainText("시작 전에 할 일 3건");
        }
        if (state === "first") {
          await expect(main.getByRole("alert")).toHaveCount(0);
          await expect(rail.locator(".chip--danger, .btn--danger")).toHaveCount(0);
          await expect(rail.getByRole("link", { name: "법인 등록", exact: true })).toHaveCount(1);
          await expect(rail.getByRole("link", { name: "사업장 등록", exact: true })).toHaveCount(0);
          // Go-live's blockers wait in its pane: opened from its row, it lists them with the one fix no step row offers.
          if (width === 1440) {
            await rows.last().focus();
            await page.keyboard.press("Enter");
            await expect(pane.locator("[data-setup-blocker]")).toHaveCount(3);
            await expect(pane.locator("[data-setup-blockers]").getByRole("link")).toHaveCount(1);
            await expect(pane.getByRole("link", { name: "이용약관 동의", exact: true })).toHaveAttribute("href", "/setup/go-live");
          }
        }
        for (const [index, step] of checklist.steps.entries()) {
          if (step.state === "blocked" && ["create_legal_entity", "create_workplace"].includes(step.remedy ?? "")) {
            await expect(rows.nth(index)).toContainText("대기 ·");
            await expect(rows.nth(index).getByRole("link")).toHaveCount(0);
          }
        }
        // The page head carries the setup history and the org sheet, for whoever may change the org.
        const history = main.getByRole("link", { name: "설정 단계 기록", exact: true });
        const sheet = main.getByRole("button", { name: t("setup.bulk.download"), exact: true });
        if (checklist.steps.some(s => s.key === "org" && s.can_act)) {
          await expect(history).toHaveAttribute("href", "/org/history");
          await expect(sheet).toBeVisible();
        } else {
          await expect(history).toHaveCount(0);
          await expect(sheet).toHaveCount(0);
        }
        if (state === "attention") {
          await expect(rows.nth(2)).toContainText("부서 없는 직원 3명");
          await expect(rows.nth(6)).toContainText("미배치 18");
          await expect(rows.nth(6).getByRole("link")).toHaveCount(1);
        }
        if (state === "long") await expect(main.getByText("2,000", { exact: true })).toBeVisible();
        if (state === "passkey") await expect(rail.locator('[data-step][aria-current="step"]')).toContainText("패스키 등록");
      }
      for (const theme of ["light", "dark"]) {
        await page.evaluate(value => { document.documentElement.dataset.theme = value; }, theme);
        await fits(page, `home-setup/${state}/${width}/${theme}`);
        await page.screenshot({ path: info.outputPath(`home-${width}-${theme}.png`), fullPage: true });
        await expectAxe(page, `home-setup/${state}/${width}/${theme}`);
        if (await rail.count()) {
          await rail.locator("[data-step]").last().scrollIntoViewIfNeeded();
          await page.screenshot({ path: info.outputPath(`home-${width}-${theme}-go-live.png`), fullPage: true });
          await page.evaluate(() => { window.scrollTo(0, 0); document.querySelector("main")?.scrollTo(0, 0); });
        }
      }
      expect(errors).toEqual([]);
      expect(fixture.unexpected).toEqual([]);
    } finally {
      await page.close();
      fixture.release();
    }
  });
}

for (const width of [1440, 390]) test(`setup rail gallery at ${width}px`, async ({ page }) => {
  await page.setViewportSize({ width, height: 900 });
  const fixture = await mockScreen(page, homeSetupScreen, "empty");
  await mockNavigate(page, "/_gallery");
  if (width === 390) {
    await expect(page.getByRole("dialog")).toBeVisible();
    await page.keyboard.press("Escape");
  }
  const rail = page.getByRole("region", { name: "운영 준비", exact: true });
  await rail.scrollIntoViewIfNeeded();
  await expect(rail.getByRole("heading", { level: 3 })).toHaveCount(3);
  await expect(rail.getByRole("progressbar", { name: "운영 준비", exact: true })).toHaveAttribute("aria-valuenow", "2");
  await expect(rail.getByRole("progressbar")).toHaveAttribute("aria-valuemax", "7");
  expect(await rail.evaluate(el => el.scrollWidth - el.clientWidth)).toBe(0);
  expect(fixture.unexpected).toEqual([]);
  fixture.release();
});

/**
 * A tenant that went live just now, inside the receipt window, with nothing in its inbox; `held` delays the receipt and
 * `phase` the checklist.
 */
async function mockReceiptHome(page: Page, held?: Promise<void>, phase?: Promise<void>) {
  const startedAt = new Date().toISOString();
  await mockRoute(page, "get", "/api/v1/users/me", {
    status: 200,
    json: { ...user, is_tenant_ops: true, tenant: { name: "화면 검증 회사", phase: "OPERATING", go_live_at: startedAt } },
  });
  await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: { ...screenAccess("/", "OPERATING"), is_ops: true } });
  await mockRoute(page, "get", "/api/v1/settings", {
    status: 200,
    json: {
      can_change: false,
      items: [{
        key: "onboarding.receipt_days", kind: { type: "int", unit: "days" }, default: 7, value: 7,
        looser_when: "neutral", governance: "tenant", legal_basis: null, version: "code_default",
        effective_from: null, scheduled: [], source: { layer: "code_default", scope_entity_id: null }, chain: [],
      }],
    },
  });
  await mockRoute(page, "get", "/api/v1/onboarding/checklist", async () => {
    await phase;
    return { status: 200, json: { ...operatingChecklist, steps: homeSetupChecklist("ready").steps, phase: "OPERATING" as const, go_live_at: startedAt, done: 9, total: 9 } };
  });
  await mockRoute(page, "get", "/api/v1/onboarding/go-live/receipt", async () => {
    await held;
    return { status: 200, json: {
      go_live_at: startedAt, go_live_by: id(1), preview_digest: "a".repeat(64), facts_snapshot: { ...previewData("ready").facts, employees: 0 }, facts_snapshot_version: 1,
    } };
  });
  await mockRoute(page, "get", "/api/v1/me/action-inbox", { status: 200, json: inbox(0) });
}

for (const width of [1440, 390]) test(`home post-go-live receipt link at ${width}px @ui-state`, async ({ page }) => {
  await page.setViewportSize({ width, height: 900 });
  const fixture = await mockScreen(page, homeSetupScreen, "empty");
  await mockReceiptHome(page);
  try {
    await page.goto("/");
    const main = page.getByRole("main");
    await expect(main.getByRole("region", { name: /운영 준비|^시작$/ })).toHaveCount(0);
    await expect(main.locator("[data-setup-receipt]").getByRole("link", { name: "운영 시작 기록 보기", exact: true })).toHaveAttribute("href", "/setup/go-live");
    await expect(main.locator("[data-setup-receipt]").getByRole("link", { name: t("setup.bulk.history"), exact: true })).toHaveAttribute("href", "/org/history");
    await expect(main.locator("[data-setup-receipt]").getByText(t("setup.receipt.recorded"), { exact: false })).toBeVisible();
    await expect(main.locator("[data-setup-receipt]").getByRole("link", { name: t("setup.action.employees"), exact: true })).toHaveClass(/btn--primary/);
    await expect(main.locator("[data-setup-receipt]").getByRole("link", { name: t("setup.action.import"), exact: true })).toHaveAttribute("href", "/people/import");
    for (const theme of ["light", "dark"]) {
      await page.evaluate(value => { document.documentElement.dataset.theme = value; }, theme);
      await fits(page, `home-setup/receipt/${width}/${theme}`);
      await page.screenshot({ path: test.info().outputPath(`home-${width}-${theme}.png`), fullPage: true });
      await expectAxe(page, `home-setup/receipt/${width}/${theme}`);
    }
    expect(fixture.unexpected).toEqual([]);
  } finally {
    await page.close();
    fixture.release();
  }
});

/** Whether Home is drawn unseen, under the phase band's hold, once its inbox has answered and while the phase is unknown. */
async function drawnBeforePhase(page: Page, answered: Promise<Response>) {
  await (await answered).finished();
  return page.locator("[data-phase-pending] #home-title").waitFor({ state: "attached", timeout: 1_000 }).then(() => true, () => false);
}

for (const late of ["receipt", "phase and receipt"] as const) test(`home post-go-live receipt arrives with Home, never under the queue it sits above (late ${late}) @ui-state`, async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 900 });
  await page.addInitScript(recordShifts);
  const fixture = await mockScreen(page, homeSetupScreen, "empty");
  const held = Promise.withResolvers<void>();
  const phase = Promise.withResolvers<void>();
  if (late === "receipt") phase.resolve();
  const requested = page.waitForRequest(request => new URL(request.url()).pathname === "/api/v1/onboarding/go-live/receipt");
  const answered = page.waitForResponse(response => new URL(response.url()).pathname === "/api/v1/me/action-inbox");
  await mockReceiptHome(page, held.promise, phase.promise);
  try {
    await page.goto("/");
    if (late === "phase and receipt") {
      // Drawn now, Home would go again for the receipt this phase calls for.
      expect(await drawnBeforePhase(page, answered), "Home drawn before the phase answered").toBe(false);
      phase.resolve();
    }
    await requested;
    await page.evaluate(() => document.fonts.ready);
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    await page.evaluate(clearShifts);
    held.resolve();
    await expect(page.getByRole("main").locator("[data-setup-receipt]").getByRole("link", { name: t("setup.action.employees"), exact: true })).toBeVisible();
    await expectStable(page, "home receipt arrival");
    expect(fixture.unexpected).toEqual([]);
  } finally {
    held.resolve();
    phase.resolve();
    await page.close();
    fixture.release();
  }
});

test("home asks for each list once when its inbox answers before the phase @ui-state", async ({ page }) => {
  const fixture = await mockScreen(page, homeSetupScreen, "empty");
  const [phase, receipt, answers] = [Promise.withResolvers<void>(), Promise.withResolvers<void>(), Promise.withResolvers<void>()];
  const lists = ["/api/v1/employees/facets", "/api/v1/org-structure"];
  const asked: string[] = [];
  page.on("request", request => { asked.push(new URL(request.url()).pathname); });
  await page.route(url => lists.includes(url.pathname), async route => { await answers.promise; await route.fallback().catch(() => undefined); });
  const answered = page.waitForResponse(response => new URL(response.url()).pathname === "/api/v1/me/action-inbox");
  const requested = page.waitForRequest(request => new URL(request.url()).pathname === "/api/v1/onboarding/go-live/receipt");
  await mockReceiptHome(page, receipt.promise, phase.promise);
  await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: {
    ...screenAccess("/", "OPERATING"), is_ops: true, entries: [...screenAccess("/org").entries, ...screenAccess("/people").entries],
  } });
  await mockRoute(page, "get", "/api/v1/me/action-inbox", { status: 200, json: inbox(3) });
  try {
    await page.goto("/");
    await drawnBeforePhase(page, answered);
    phase.resolve();
    await requested;
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    receipt.resolve();
    await expect(page.getByRole("main").locator("[data-setup-receipt]")).toBeVisible();
    for (const list of lists) await expect.poll(() => asked.filter(path => path === list).length, list).toBe(1);
    answers.resolve();
    await expect(page.getByRole("main").getByRole("heading", { level: 1 })).toBeVisible();
    expect(lists.map(list => asked.filter(path => path === list).length)).toEqual([1, 1]);
    expect(fixture.unexpected).toEqual([]);
  } finally {
    phase.resolve();
    receipt.resolve();
    answers.resolve();
    await page.close();
    fixture.release();
  }
});

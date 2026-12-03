// SPDX-License-Identifier: LicenseRef-Proprietary
import { installFaultClock } from "./fault-clock";
import { expect } from "@playwright/test";
import { test } from "../locale-fixture";
import { i18n, loadCatalog, LOCALES, t } from "@console/i18n";
import { expectAxe, fits } from "../a11y";
import { failure, id, screenAccess, user } from "../mock/fixtures";
import { mockRoute } from "../mock/route";
import { previewData } from "../mock/onboarding";
import { mockScreen } from "../mock/screen";
import { homeSetupChecklist, homeSetupScreen } from "./home-setup";
import { scroller } from "../shell";
import { expectClassic, experienceState } from "../experience";

const states = ["loading", "failed", "refused", "blocked", "ready", "receipt", "legacy-receipt", "missing-receipt", "unknown-receipt"] as const;

for (const locale of LOCALES) for (const width of [1440, 390]) for (const changedDigest of [false, true]) {
  test(`go-live: failed refresh recovers with ${changedDigest ? "changed" : "same"} digest in ${locale} at ${width}px @ui-state`, async ({ page }, info) => {
    await loadCatalog(locale);
    i18n.set(locale);
    const text = t;
    await page.addInitScript(value => localStorage.setItem("console.locale", value), locale);
    info.annotations.push({ type: "registry", description: "setup-go-live--go-live-disabled-with-reason" });
    await page.setViewportSize({ width, height: 900 });
    const fixture = await mockScreen(page, homeSetupScreen, "empty");
    await installFaultClock(page);
    const preview = previewData("ready");
    preview.blockers = [{ code: "terms_not_accepted", count: null, remedy: "accept_terms", records: [] }];
    let accepted = false;
    let recover = false;
    let writes = 0;
    await mockRoute(page, "get", "/api/v1/users/me", { status: 200, json: { ...user, is_tenant_ops: true, tenant: { name: "화면 검증 회사", phase: "SETUP", go_live_at: null } } });
    await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: { ...screenAccess("/setup/go-live", "SETUP"), is_ops: true } });
    await mockRoute(page, "get", "/api/v1/onboarding/go-live/preview", () => accepted && !recover
      ? { status: 503, json: failure("service_unavailable") }
      : { status: 200, json: { ...preview, digest: recover && changedDigest ? "changed-preview" : preview.digest, blockers: accepted ? [] : preview.blockers } });
    const terms = { version: "2026-10-01", sha256: "a".repeat(64), body: "서비스 이용약관" };
    await mockRoute(page, "get", "/api/v1/onboarding/terms", { status: 200, json: { ...terms, privacy: { ...terms, policy_url: "https://example.test/privacy", review_pending: false } } });
    await page.route("**/api/v1/onboarding/terms", route => {
      if (route.request().method() !== "POST") return route.fallback();
      accepted = true;
      return route.fulfill({ status: 204 });
    });
    await mockRoute(page, "post", "/api/v1/onboarding/go-live", () => { writes++; return { status: 503, json: failure("service_unavailable") }; });
    try {
      await page.goto("/setup/go-live");
      const main = page.getByRole("main");
      const start = main.getByRole("button", { name: text("setup.golive.start"), exact: true });
      const ack = main.getByRole("checkbox", { name: text("setup.golive.soleHolder"), exact: true });
      await ack.check();
      await main.getByRole("button", { name: text("setup.terms.read"), exact: true }).click();
      await main.getByRole("button", { name: text("setup.terms.accept"), exact: true }).click();
      const retry = main.getByRole("button", { name: text("common.retry"), exact: true });
      await expect(retry).toBeVisible();
      await expect(start).toHaveAttribute("aria-disabled", "true");
      await expect(start).toHaveAccessibleDescription(text("setup.golive.refreshFailed"));
      const banner = main.getByRole("status").filter({ has: page.getByRole("button", { name: text("common.retry"), exact: true }) });
      await expect(banner).toContainText(text("setup.golive.refreshFailed"));
      expect((await banner.innerText()).split(text("setup.golive.refreshFailed"))).toHaveLength(2);
      await expect(banner).not.toContainText(text("common.read.stale"));
      await main.evaluate(el => { el.scrollTop = el.scrollHeight; });
      await retry.click({ trial: true });
      const box = await retry.boundingBox();
      expect(box!.y).toBeGreaterThanOrEqual(0);
      expect(box!.y + box!.height).toBeLessThanOrEqual(900);
      await expect(ack).toBeChecked();
      for (const theme of ["light", "dark"]) {
        await page.evaluate(value => { document.documentElement.dataset.theme = value; }, theme);
        await fits(page, `go-live/refresh-failed/${locale}/${width}/${theme}`);
        await page.screenshot({ path: info.outputPath(`refresh-failed-${theme}.png`), fullPage: true });
      }
      await expectAxe(page, `go-live/refresh-failed/${locale}/${width}`);
      recover = true;
      await retry.click();
      if (changedDigest) {
        await expect(ack).not.toBeChecked();
        await expect(start).toHaveAttribute("aria-disabled", "true");
        await ack.check();
      }
      await expect(start).not.toHaveAttribute("aria-disabled", "true");
      await expect(ack).toBeChecked();
      await expect(retry).toHaveCount(0);
      expect(writes).toBe(0);
      expect(fixture.unexpected).toEqual([]);
    } finally { await page.close(); fixture.release(); }
  });
}

for (const state of states) for (const width of [1440, 390]) {
  test(`go-live: ${state} at ${width}px @ui-state`, async ({ page }, info) => {
    if (state === "failed") info.annotations.push({ type: "registry", description: "setup-go-live--load-failed-common-loadfailed-retry-operationid" });
    await page.setViewportSize({ width, height: 900 });
    const fixture = await mockScreen(page, homeSetupScreen, "empty");
    if (state === "failed") await installFaultClock(page);
    const isReceipt = state.endsWith("receipt");
    await mockRoute(page, "get", "/api/v1/users/me", { status: 200, json: {
      ...user, is_tenant_ops: true, tenant: { name: "화면 검증 회사", phase: isReceipt ? "OPERATING" : "SETUP", go_live_at: isReceipt ? "2026-10-26T09:00:00Z" : null },
    } });
    await mockRoute(page, "get", "/api/v1/access/me", () => ({
      status: 200, json: { ...screenAccess("/setup/go-live", isReceipt ? "OPERATING" : "SETUP"), is_ops: true },
    }));
    await mockRoute(page, "get", "/api/v1/onboarding/go-live/receipt", () => {
      if (state === "missing-receipt") return { status: 404, json: failure("go_live_receipt_not_found") };
      return { status: 200, json: {
        go_live_at: "2026-10-25T09:00:00Z", go_live_by: id(1), preview_digest: "a".repeat(64),
        facts_snapshot_version: state === "unknown-receipt" ? 2 : 1,
        facts_snapshot: state === "legacy-receipt" ? null : { ...previewData("ready").facts, entities: 7, employees: 42 },
      } };
    });
    await mockRoute(page, "get", "/api/v1/onboarding/checklist", { status: 200, json: homeSetupChecklist("all-done") });
    let release!: () => void;
    const held = new Promise<void>(resolve => { release = resolve; });
    await mockRoute(page, "get", "/api/v1/onboarding/go-live/preview", async () => {
      if (state === "loading") await held;
      if (state === "failed") return { status: 503, json: failure("service_unavailable") };
      if (state === "refused") return { status: 403, json: failure("forbidden") };
      return { status: 200, json: previewData(state) };
    });
    const errors: string[] = [];
    page.on("pageerror", error => errors.push(error.message));
    try {
      await page.goto("/setup/go-live");
      const main = page.getByRole("main");
      const start = main.getByRole("button", { name: t("setup.golive.start"), exact: true });
      if (state === "loading") {
        await expect(main.locator('[aria-busy="true"]').last()).toBeVisible({ timeout: 20_000 });
        await expect(start).toHaveCount(0);
      } else if (state === "failed") {
        await expect(main.getByText(t("common.loadFailed.title"), { exact: true })).toBeVisible();
        await expect(main.getByRole("button", { name: t("common.retry"), exact: true })).toBeVisible();
        await expect(start).toHaveCount(0);
      } else if (state === "refused") {
        await expect(main.getByRole("region", { name: t("common.denied.title.plain") })).toBeVisible();
        await expect(start).toHaveCount(0);
      } else if (state === "missing-receipt") {
        await expect(main.getByText(t("setup.error.go_live_receipt_not_found"), { exact: true })).toBeVisible();
        await expect(main.getByText(t("setup.receipt.started.title"), { exact: true })).toHaveCount(0);
        await expect(start).toHaveCount(0);
      } else if (state.endsWith("receipt")) {
        await expect(main.getByText(t("setup.receipt.started.title"), { exact: true })).toBeVisible();
        await expect(main.getByText("digest-receipt", { exact: true })).toHaveCount(0);
        await expect(main.getByRole("link", { name: t("setup.bulk.history"), exact: true })).toHaveAttribute("href", "/org/history");
        await expect(main.getByText(t("setup.golive.item.already_operating"), { exact: true })).toHaveCount(0);
        await expect(start).toHaveCount(0);
        await expect(main.getByRole("heading", { name: t(state === "legacy-receipt" ? "setup.receipt.unrecorded" : state === "unknown-receipt" ? "setup.receipt.unsupported" : "setup.receipt.recorded"), exact: true })).toBeVisible();
        if (state === "legacy-receipt" || state === "unknown-receipt") {
          await expect(main.getByText(t(state === "legacy-receipt" ? "setup.receipt.unrecorded" : "setup.receipt.unsupported"), { exact: true })).toBeVisible();
        } else {
          // A card region in Classic; in Console the section its heading opens.
          const recorded = main.getByRole("region", { name: t("setup.receipt.recorded"), exact: true })
            .or(main.getByRole("heading", { name: t("setup.receipt.recorded"), exact: true }).locator("xpath=ancestor::section[1]"));
          await expect(recorded.getByText("42", { exact: true })).toBeVisible();
          await expect(recorded.getByText("2,000", { exact: true })).toHaveCount(0);
          await expect(recorded.locator("time")).toHaveAttribute("datetime", "2026-10-25T09:00:00Z");
        }
        for (const theme of ["light", "dark"]) {
          await page.evaluate(value => { document.documentElement.dataset.theme = value; }, theme);
          await fits(page, `go-live/${state}/${width}/${theme}`);
          await page.screenshot({ path: test.info().outputPath(`${state}-${width}-${theme}.png`), fullPage: true });
          await expectAxe(page, `go-live/${state}/${width}/${theme}`);
        }
      } else {
        const back = main.getByRole("link", { name: t("common.back"), exact: true });
        const ack = main.getByRole("checkbox", { name: t("setup.golive.soleHolder"), exact: true });
        await expect(start).toBeVisible();
        await expect(back).toBeVisible();
        await expect(ack).toBeVisible();
        await expect(start).toHaveAttribute("aria-disabled", "true");
        if (state === "ready") {
          await expect(start).toHaveAccessibleDescription(t("setup.golive.ackNeeded"));
          await ack.check();
          await expect(start).not.toHaveAttribute("aria-disabled", "true");
        } else {
          await expect(start).toHaveAccessibleDescription(t("setup.golive.blocked", { count: 1 }));
          await expect(main.getByText(t("uiBlocker.who"), { exact: true })).toHaveCount(0);
        }
        for (const theme of ["light", "dark"]) {
          await page.evaluate(value => { document.documentElement.dataset.theme = value; }, theme);
          await fits(page, `go-live/${state}/${width}/${theme}`);
          await expectAxe(page, `go-live/${state}/${width}/${theme}`);
        }
      }
      await fits(page, `go-live/${state}/${width}`);
      await expectAxe(page, `go-live/${state}/${width}`);
      expect(errors).toEqual([]);
      expect(fixture.unexpected).toEqual([]);
    } finally {
      await page.close();
      release();
      fixture.release();
    }
  });
}

// Where the commands sit is the style's. Classic scrolls main under a sticky action bar that keeps both commands in
// the first view, side by side at desk width. Console ends the scrolled content with the commands, start after back;
// no board draws go-live, so that is the render's value, and at 390 it owes only the invariants.
for (const experience of ["baseline", "console"] as const) test.describe(() => {
  test.use({ storageState: experienceState(experience) });
  for (const state of ["blocked", "ready"] as const) for (const width of experience === "baseline" ? [1440, 390] : [1440]) {
    test(`go-live: ${state} commands ${experience === "baseline" ? "stay in the first view" : "end the page"} at ${width}px in ${experience} @ui-state${experience === "baseline" ? " @baseline" : ""}`, async ({ page }) => {
      await page.setViewportSize({ width, height: 900 });
      const fixture = await mockScreen(page, homeSetupScreen, "empty");
      await mockRoute(page, "get", "/api/v1/users/me", { status: 200, json: { ...user, is_tenant_ops: true, tenant: { name: "Screen Test Company", phase: "SETUP", go_live_at: null } } });
      await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: { ...screenAccess("/setup/go-live", "SETUP"), is_ops: true } });
      await mockRoute(page, "get", "/api/v1/onboarding/checklist", { status: 200, json: homeSetupChecklist("all-done") });
      await mockRoute(page, "get", "/api/v1/onboarding/go-live/preview", { status: 200, json: previewData(state) });
      try {
        await page.goto("/setup/go-live");
        if (experience === "baseline") await expectClassic(page);
        const main = page.getByRole("main");
        const start = main.getByRole("button", { name: t("setup.golive.start"), exact: true });
        const back = main.getByRole("link", { name: t("common.back"), exact: true });
        await expect(start).toBeVisible();
        await expect(back).toBeVisible();
        if (experience === "baseline") {
          expect(await main.evaluate(el => el.scrollHeight > el.clientHeight)).toBe(true);
          expect(await main.evaluate(el => el.scrollTop)).toBe(0);
          const [startBox, backBox] = await Promise.all([start.boundingBox(), back.boundingBox()]);
          expect(startBox!.y).toBeGreaterThanOrEqual(0);
          expect(startBox!.y + startBox!.height).toBeLessThanOrEqual(900);
          expect(backBox!.y + backBox!.height).toBeLessThanOrEqual(900);
          if (width === 1440) {
            expect(Math.abs(startBox!.y - backBox!.y)).toBeLessThanOrEqual(4);
            expect(startBox!.x).toBeGreaterThan(backBox!.x + backBox!.width);
          }
        } else {
          expect(await (await scroller(page)).evaluate(el => el.scrollHeight > el.clientHeight)).toBe(true);
          await start.scrollIntoViewIfNeeded();
          await expect(start).toBeInViewport();
          await expect(back).toBeInViewport();
          const [startBox, backBox] = await Promise.all([start.boundingBox(), back.boundingBox()]);
          expect(Math.abs(startBox!.y - backBox!.y)).toBeLessThanOrEqual(4);
          expect(startBox!.x).toBeGreaterThan(backBox!.x + backBox!.width);
        }
        expect(fixture.unexpected).toEqual([]);
      } finally { await page.close(); fixture.release(); }
    });
  }
});

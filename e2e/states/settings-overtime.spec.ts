// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import type { components } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { EXPERIENCE_KEY } from "../../apps/web/src/lib/prefs";
import { expectAxe, fits } from "../a11y";
import { AT, failure, id, screenAccess, user } from "../mock/fixtures";
import { mockRoute } from "../mock/route";
import { mockScreen } from "../mock/screen";
import { faultAttempts } from "./fault-clock";
import { settingsOvertimeScreen } from "./registry";
import type { SettingsOvertimeState } from "./settings-overtime";

type S = components["schemas"];

test.beforeAll(() => loadCatalog("ko"));

const scopeId = id(33);
const sampleAttestation: S["OvertimeRuleAttestation"] = {
  id: id(36),
  scope_entity_id: scopeId,
  confirmed_on: "2026-09-21",
  rule_reference: "Article 7",
  worker_notice_method: "Written notice",
  statutory_basis: "Synthetic fixture",
  recorded_by: user.id,
  recorded_by_name: "Alex Kim",
  created_at: AT,
};

for (const state of Object.keys(settingsOvertimeScreen.states) as SettingsOvertimeState[]) {
  for (const width of [1440, 390]) {
    test(`Console ${settingsOvertimeScreen.key}: ${state} at ${width}px @ui-state`, async ({ page }) => {
      const errors: string[] = [];
      page.on("pageerror", error => errors.push(error.message));
      await page.setViewportSize({ width, height: 900 });
      await page.addInitScript(expKey => {
        localStorage.setItem(expKey, "console");
      }, EXPERIENCE_KEY);

      const fixture = await mockScreen(page, settingsOvertimeScreen, state === "failed" ? "failed" : "populated");
      await mockRoute(page, "get", "/api/v1/access/me", {
        status: 200,
        json: {
          ...screenAccess("/", "OPERATING"),
          entries: (["view", "approve"] as const).map<S["AccessEffectiveEntry"]>(level => ({
            level,
            domain: "attendance",
            enforcement: "ENFORCED",
            role_name_ko: "Attendance",
            role_id: id(34),
            grant_id: id(35),
            valid_from: AT,
            caveats: [],
            scope: { kind: "LEGAL_ENTITY", node_id: scopeId, node_name: "Assembly", include_descendants: true },
          })),
        },
      });

      let releaseRead!: () => void;
      const heldRead = new Promise<void>(resolve => {
        releaseRead = resolve;
      });
      let attempts = 0;

      await mockRoute(page, "get", "/api/v1/settings/overtime-attestations", async () => {
        attempts++;
        if (state === "loading") await heldRead;
        if (state === "failed") return { status: 503, json: failure("service_unavailable") };
        if (state === "refused") return { status: 403, json: failure("forbidden") };
        if (state === "empty") return { status: 200, json: { items: [], can_record: true } };
        return { status: 200, json: { items: [sampleAttestation], can_record: true } };
      });

      try {
        await page.goto(settingsOvertimeScreen.path);
        const main = page.getByRole("main");
        await expect(main.getByRole("heading", { level: 1, name: t("setup.step.overtime"), exact: true })).toBeVisible();
        await expect(main.getByRole("heading", { name: "Assembly", exact: true })).toBeVisible();

        if (state === "loading") {
          await expect(main.locator('[aria-busy="true"]').last()).toBeVisible();
          await fits(page, `${settingsOvertimeScreen.key}/loading/${width}`);
          await expectAxe(page, `${settingsOvertimeScreen.key}/loading/${width}`);
          releaseRead();
          await expect(main.getByText(sampleAttestation.rule_reference, { exact: true })).toBeVisible();
        } else if (state === "failed") {
          const retry = main.getByRole("button", { name: t("common.retry"), exact: true });
          await expect(retry).toBeVisible({ timeout: 20_000 });
          await expect(main.getByText(fixture.operationId, { exact: true })).toBeVisible();
          // overtimeAttestationsQuery sets retry: false, so the initial failure makes 1 attempt and manual retry sends the next.
          expect(attempts).toBe(1);
          await fits(page, `${settingsOvertimeScreen.key}/failed/${width}`);
          await expectAxe(page, `${settingsOvertimeScreen.key}/failed/${width}`);
          await retry.click();
          await expect.poll(() => attempts).toBe(2);
        } else if (state === "refused") {
          await expect(main.getByRole("button", { name: t("common.retry"), exact: true })).toBeVisible();
          await expect(main.getByText(fixture.operationId, { exact: true })).toBeVisible();
          await expect(main.getByRole("button", { name: t("settingsHub.attestation.recordAction"), exact: true })).toHaveCount(0);
          await fits(page, `${settingsOvertimeScreen.key}/refused/${width}`);
          await expectAxe(page, `${settingsOvertimeScreen.key}/refused/${width}`);
        } else if (state === "empty") {
          await expect(main.getByText(t("settingsHub.attestation.empty"), { exact: true })).toBeVisible();
          await expect(main.getByRole("button", { name: t("settingsHub.attestation.recordAction"), exact: true })).toBeVisible();
          await fits(page, `${settingsOvertimeScreen.key}/empty/${width}`);
          await expectAxe(page, `${settingsOvertimeScreen.key}/empty/${width}`);
        } else {
          await expect(main.getByText(sampleAttestation.rule_reference, { exact: true })).toBeVisible();
          await expect(main.getByRole("button", { name: t("settingsHub.attestation.recordAction"), exact: true })).toBeVisible();
          await fits(page, `${settingsOvertimeScreen.key}/populated/${width}`);
          await expectAxe(page, `${settingsOvertimeScreen.key}/populated/${width}`);
        }

        expect(errors).toEqual([]);
        expect(fixture.unexpected).toEqual([]);
      } finally {
        releaseRead();
        fixture.release();
      }
    });
  }
}

for (const width of [1440, 390]) {
  test(`Console ${settingsOvertimeScreen.key}: access-failed at ${width}px @ui-state`, async ({ page }) => {
    const errors: string[] = [];
    page.on("pageerror", error => errors.push(error.message));
    await page.setViewportSize({ width, height: 900 });
    await page.addInitScript(expKey => {
      localStorage.setItem(expKey, "console");
    }, EXPERIENCE_KEY);

    const fixture = await mockScreen(page, settingsOvertimeScreen, "failed");
    let accessAttempts = 0;
    await mockRoute(page, "get", "/api/v1/access/me", () => {
      accessAttempts++;
      return { status: 503, json: failure("service_unavailable") };
    });

    try {
      await page.goto(settingsOvertimeScreen.path);
      const main = page.getByRole("main");
      await expect(main.getByRole("heading", { name: t("common.loadFailed.title"), exact: true })).toBeVisible({
        timeout: 20_000,
      });
      expect(accessAttempts).toBe(faultAttempts);
      await fits(page, `${settingsOvertimeScreen.key}/access-failed/${width}`);
      await expectAxe(page, `${settingsOvertimeScreen.key}/access-failed/${width}`);
      expect(errors).toEqual([]);
      expect(fixture.unexpected).toEqual([]);
    } finally {
      fixture.release();
    }
  });
}

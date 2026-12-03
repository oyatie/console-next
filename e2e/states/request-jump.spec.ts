// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { expectAxe, fits } from "../a11y";
import { expectClassic } from "../experience";
import { AT, failure, id } from "../mock/fixtures";
import { mockRoute } from "../mock/route";
import { mockScreen } from "../mock/screen";
import { screens } from "./registry";

test.beforeAll(() => loadCatalog("ko"));

for (const width of [1440, 390]) for (const theme of ["light", "dark"]) for (const missing of [false, true]) {
  test(`Home request key lookup ${missing ? "not found" : "refused"} by keyboard at ${width}px ${theme} @ui-state`, async ({ page }, info) => {
    await page.setViewportSize({ width, height: 900 });
    await page.addInitScript(value => localStorage.setItem("console.theme", value), theme);
    const fixture = await mockScreen(page, screens[0], "empty");
    let reads = 0;
    const key = missing ? "request/with?reserved#characters" : id(99);
    await mockRoute(page, "get", "/api/v1/requests/{key}", () => {
      reads++;
      return missing ? { status: 404, json: failure("request_not_found") } : { status: 200, json: {
        id: id(99), idempotency_key: id(99), command: "POST /api/v1/change-requests/{id}/decide",
        state: "REFUSED" as const, created_at: AT, deadline: null, settled_at: AT, inputs_masked: {}, result: null,
        refusal_code: "change_request_not_assignee", masked: false, touched: [],
      } };
    });
    try {
      await page.goto("/");
      await expect(page.getByRole("heading", { name: t("home.noWork.title"), exact: true })).toBeVisible();
      await page.getByRole("banner").getByRole("button", { name: new RegExp(t("shell.jumpLabel")) }).click();
      const palette = page.getByRole("dialog", { name: t("shell.jumpLabel"), exact: true });
      const input = palette.getByRole("searchbox");
      await expect(input).toHaveAttribute("placeholder", t("shell.jump"));
      await input.fill(`  ${key}  `);
      const result = palette.getByRole("menuitem", { name: t("requestOutcome.find"), exact: true });
      await expect(result).toBeVisible();
      expect(reads, "a pasted key must not be looked up until selected").toBe(0);
      await fits(page, `request jump/${width}/${theme}`);
      await page.screenshot({ path: info.outputPath(`${missing ? "missing" : "refused"}.png`), fullPage: true });
      await expectAxe(page, `request jump/${width}/${theme}`);
      await result.press("Enter");
      await expect(palette).toHaveCount(0);
      await expect(page).toHaveURL(new RegExp(`/requests/${encodeURIComponent(key).replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`));
      const main = page.getByRole("main", { name: t("shell.main"), exact: true });
      await expect(main).toContainText(t(missing ? "requestOutcome.notFound" : "common.failed.code.change_request_not_assignee"));
      await fits(page, `request resolver/${width}/${theme}`);
      await page.screenshot({ path: info.outputPath("outcome.png"), fullPage: true });
      await expectAxe(page, `request resolver/${width}/${theme}`);
      expect(reads).toBe(1);
      expect(fixture.unexpected).toEqual([]);
    } finally { await page.close(); fixture.release(); }
  });
}

test("the command chord opens the jump dialog", async ({ page }) => {
  const fixture = await mockScreen(page, screens[0], "empty");
  try {
    await page.goto("/");
    await expect(page.getByRole("heading", { name: t("home.noWork.title"), exact: true })).toBeVisible();
    await page.keyboard.press("ControlOrMeta+KeyK");
    const palette = page.getByRole("dialog", { name: t("shell.jumpLabel"), exact: true });
    await expect(palette).toBeVisible();
    expect(fixture.unexpected).toEqual([]);
  } finally { await page.close(); fixture.release(); }
});

for (const experience of ["console", "baseline"] as const) {
  test(`my command history can recover and open an older receipt in ${experience} ${experience === "baseline" ? "@baseline" : ""}`, async ({ page }) => {
    const fixture = await mockScreen(page, screens[0], "empty");
    const receipt = {
      id: id(71), idempotency_key: id(72), command: "POST /api/v1/employees",
      state: "APPLIED" as const, created_at: AT, deadline: null, settled_at: AT,
      inputs_masked: {}, result: null, refusal_code: null, masked: false,
      touched: [{ type: "employee", id: id(70), audit_id: id(69), branch_id: null }],
    };
    let failing = true;
    await mockRoute(page, "get", "/api/v1/me/requests", req => {
      if (failing) return { status: 503, json: failure("unavailable") };
      const offset = Number(new URL(req.url()).searchParams.get("offset"));
      const items = offset ? [receipt] : Array.from({ length: 50 }, (_, i) => ({ ...receipt, id: id(i + 101) }));
      return { status: 200, json: { items, total: 51, offset, limit: 50 } };
    });
    await mockRoute(page, "get", "/api/v1/requests/{key}", { status: 200, json: receipt });
    try {
      await page.goto("/requests");
      if (experience === "baseline") await expectClassic(page);
      const history = page.getByRole("region", { name: t("requestOutcome.myHistory.title") });
      await expect(history.getByRole("button", { name: t("common.retry") })).toBeVisible({ timeout: 3000 });
      failing = false;
      await history.getByRole("button", { name: t("common.retry") }).click();
      await page.getByRole("textbox", { name: t("requestOutcome.lookup") }).fill(id(75));
      await history.getByRole("button", { name: t("common.page.next") }).click();
      await expect(history.getByText(receipt.id, { exact: true })).toBeVisible();
      await expect(history.getByText(t("accessLog.target.employee"), { exact: false })).toBeVisible();
      await history.getByRole("link", { name: t("requestOutcome.myHistory.open") }).click();
      await expect(page).toHaveURL(new RegExp(`/requests/${receipt.id}$`));
      expect(fixture.unexpected).toEqual([]);
    } finally { fixture.release(); }
  });
}

// SPDX-License-Identifier: LicenseRef-Proprietary
import { resolve } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { AxeBuilder } from "@axe-core/playwright";
import { loadCatalog, t } from "@console/i18n";
import { tr } from "@console/i18n/auth-recovery";
import type { Page } from "../lib/browser-test";
import { serveReAuth } from "./reauth-browser-fixture";

let served: Awaited<ReturnType<typeof serveReAuth>>;
let page: Page;
beforeAll(async () => { served = await serveReAuth("reauth-test"); page = served.page; }, 60_000);
afterAll(() => served?.close());

for (const draft of [false, true]) {
  test.each(["session_idle_expired", "session_expired", "session_revoked", "session_signed_out_elsewhere", "session_passkey_reset", "session_deactivated", "unknown"])(`%s initially focuses a safe target (draft=${draft})`, async reason => {
    await page.goto(`${served.url}?reason=${reason}${draft ? "&draft" : ""}`);
    const dialog = page.getByRole("dialog", { name: "다시 로그인" });
    await dialog.waitFor();
    await expect.poll(() => dialog.evaluate(el => el.contains(document.activeElement))).toBe(true);
    const expected = reason === "session_deactivated" ? "SPAN" : "BUTTON";
    await expect.poll(() => page.evaluate(() => document.activeElement?.tagName)).toBe(expected);
    expect(await page.getByRole("button", { name: "저장하지 않고 로그아웃" }).evaluate(el => el === document.activeElement)).toBe(false);
    expect(await dialog.getByRole("button", { name: "코드로 로그인" }).count()).toBe(reason === "session_passkey_reset" ? 1 : 0);
  });
}

test("reset code action leaves the dialog without a logout request", async () => {
  let logouts = 0;
  await page.route("**/api/v1/auth/logout", route => { logouts++; return route.fulfill({ status: 204 }); });
  await page.goto(`${served.url}?reason=session_passkey_reset&draft#report`);
  await page.getByRole("button", { name: "코드로 로그인" }).click();
  await expect.poll(() => page.evaluate(() => (window as unknown as { destination: string }).destination)).toBe("/reauth-test?reason=session_passkey_reset&draft#report");
  await expect.poll(() => page.getByRole("dialog").count()).toBe(0);
  expect(logouts).toBe(0);
  await page.evaluate(() => (window as unknown as { returnToDraft: () => void }).returnToDraft());
  await page.getByRole("dialog", { name: "다시 로그인" }).waitFor();
  expect(await page.getByRole("button", { name: "코드로 로그인" }).count()).toBe(1);
});

test("a slip's link opened over the sign-in page fills in its code and leaves the address", async () => {
  await page.goto(`${served.url}?view=login`);
  const code = page.getByLabel(t("auth.login.code"));
  await code.waitFor();
  for (const [link, filled] of [["ABCDE-FGHJK", "ABCDEFGHJK"], ["KJHGF-EDCBA", "KJHGFEDCBA"]] as const) {
    await page.evaluate(otp => { location.hash = `otp=${otp}`; }, link);
    await expect.poll(async () => (await code.inputValue()).replace(/[^0-9A-Z]/g, "")).toBe(filled);
    expect(await page.evaluate(() => location.hash)).toBe("");
  }
});

test.each([["session_deactivated", "idle.reauth.deactivated"], ["tenant_inactive", "common.failed.code.tenant_inactive"]] as const)("the sign-in page says why after %s", async (reason, says) => {
  await page.goto(`${served.url}?view=login&ended=${reason}`);
  // The app boots after the load event; wait for the text itself so a slow runner cannot outlast the poll.
  await page.getByText(t(says)).waitFor();
  expect(await page.getByText(t(says)).isVisible()).toBe(true);
});

test("code sign-in focuses the single code field", async () => {
  await page.goto(`${served.url}?view=login`);
  // The app boots after the load event; wait for the field itself so a slow runner cannot outlast the poll.
  await page.getByLabel("로그인 코드", { exact: true }).waitFor();
  await expect.poll(() => page.getByLabel("로그인 코드", { exact: true }).evaluate(el => el === document.activeElement)).toBe(true);
  expect(await page.getByText("처음이면", { exact: false }).count()).toBe(0);
});

test.each(["reset", "login", "setup"])("%s recovery screen fits phone and desktop in both themes", async view => {
  await page.route("**/api/v1/onboarding/terms", route => route.fulfill({ json: { version: "terms", sha256: "hash", body: "서비스 이용약관", privacy: { version: "privacy", sha256: "hash", body: "개인정보 수집·이용", policy_url: "https://example.com/privacy", review_pending: false } } }));
  await page.goto(`${served.url}?${view === "reset" ? "reason=session_passkey_reset&draft" : `view=${view}`}`);
  if (view === "reset") await page.getByRole("button", { name: "코드로 로그인" }).waitFor();
  if (view === "login") await page.getByLabel("로그인 코드", { exact: true }).waitFor();
  if (view === "setup") await page.getByRole("button", { name: /동의하고 패스키 등록/, disabled: false }).waitFor();
  for (const width of [1440, 390]) {
    await page.setViewportSize({ width, height: 900 });
    await page.evaluate(() => document.fonts.ready);
    for (const theme of ["light", "dark"]) {
      await page.locator("html").evaluate((el, nextTheme) => { el.dataset.theme = nextTheme; }, theme);
      expect(await page.evaluate(() => document.scrollingElement!.scrollWidth <= innerWidth)).toBe(true);
      const { violations } = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"]).analyze();
      expect(violations.filter(v => v.impact === "serious" || v.impact === "critical")).toEqual([]);
      await page.screenshot({ path: resolve(`.cache/reauth-test/${view}-${width}-${theme}.png`) });
    }
  }
});

test("the recovery card moves no setup control when its status lands after the terms", async () => {
  await loadCatalog("ko");
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.route("**/api/v1/onboarding/terms", route => route.fulfill({ json: { version: "terms", sha256: "hash", body: "Terms", privacy: { version: "privacy", sha256: "hash", body: "Privacy", policy_url: "https://example.com/privacy", review_pending: false } } }));
  // A tenant's first operator is eligible; its status answers after the terms, as a cold read can.
  await page.route("**/api/v1/auth/recovery/status", async route => {
    await new Promise(done => setTimeout(done, 400));
    await route.fulfill({ json: { eligible: true, is_tenant_ops: true, holder_count: 1, max_holders: 3, contact: null, codes: { remaining: 0, total: 10 } } });
  });
  try {
    await page.goto(`${served.url}?view=setup`);
    const controls = [page.getByRole("button", { name: t("auth.setup.register") }), page.getByRole("button", { name: t("auth.setup.cancel") })];
    await controls[0]!.waitFor();
    const shown = await Promise.all(controls.map(control => control.boundingBox()));
    await page.getByText(tr("auth.setup.recovery.title")).first().waitFor();
    expect(await Promise.all(controls.map(control => control.boundingBox()))).toEqual(shown);
  } finally {
    await page.unroute("**/api/v1/auth/recovery/status");
  }
});

test("the recovery card's e-mail field opens only once both required items are confirmed", async () => {
  await loadCatalog("ko");
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.route("**/api/v1/onboarding/terms", route => route.fulfill({ json: { version: "terms", sha256: "hash", body: "Terms", privacy: { version: "privacy", sha256: "hash", body: "Privacy", policy_url: "https://example.com/privacy", review_pending: false } } }));
  await page.route("**/api/v1/auth/recovery/status", route => route.fulfill({ json: { eligible: true, is_tenant_ops: true, holder_count: 1, max_holders: 3, contact: null, codes: { remaining: 0, total: 10 } } }));
  try {
    await page.goto(`${served.url}?view=setup&consent=pending`);
    const fields = page.locator('input:not([type="checkbox"]):not([type="hidden"]), textarea');
    const privacy = page.getByRole("checkbox", { name: t("auth.setup.consent.privacy") });
    await privacy.waitFor();
    expect(await page.getByRole("checkbox").count()).toBe(2);
    expect(await fields.count()).toBe(0);
    await privacy.press("Space");
    expect(await fields.count()).toBe(0);
    await page.getByRole("checkbox", { name: t("auth.setup.consent.terms") }).press("Space");
    await page.getByRole("textbox", { name: tr("auth.setup.recovery.channel.EMAIL") }).waitFor();
    expect(await page.getByRole("checkbox", { name: tr("auth.setup.recovery.consent") }).count()).toBe(1);
  } finally {
    await page.unroute("**/api/v1/auth/recovery/status");
  }
});

test("a failed recovery status still opens the setup screen, without the card", async () => {
  await loadCatalog("ko");
  await page.route("**/api/v1/onboarding/terms", route => route.fulfill({ json: { version: "terms", sha256: "hash", body: "Terms", privacy: { version: "privacy", sha256: "hash", body: "Privacy", policy_url: "https://example.com/privacy", review_pending: false } } }));
  await page.route("**/api/v1/auth/recovery/status", route => route.fulfill({ status: 500, json: { code: "internal" } }));
  try {
    await page.goto(`${served.url}?view=setup`);
    await page.getByRole("button", { name: t("auth.setup.register") }).waitFor();
    expect(await page.getByText(tr("auth.setup.recovery.title")).count()).toBe(0);
  } finally {
    await page.unroute("**/api/v1/auth/recovery/status");
  }
});

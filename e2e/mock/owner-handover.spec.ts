// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { expectAxe, fits } from "../a11y";
import { AT, failure, id, token, user } from "./fixtures";
import { mockRoute } from "./route";

test.beforeAll(() => loadCatalog("ko"));

for (const width of [1440, 390]) {
  test(`the last holder names the next one after the last day, and nothing else opens at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    // The server's own answer to every other call of such a login.
    await page.route(url => url.pathname.startsWith("/api/"), route => route.fulfill({ status: 403, json: failure("owner_handover_only") }));
    await mockRoute(page, "post", "/api/v1/auth/token/refresh", { status: 200, json: token() });
    const me = { account_id: user.id, display_name: user.display_name, has_passkey: true, has_recovery_contact: false, recovery_codes_remaining: 0, designated_at: AT };
    const ops = { account_id: user.id, display_name: user.display_name, max_holders: 2, holders: [me] };
    await mockRoute(page, "get", "/api/v1/access/ops", { status: 200, json: { ...ops, candidates: [{ account_id: id(2), display_name: "Next Holder", sign_in_id: "next" }] } });
    await mockRoute(page, "post", "/api/v1/auth/passkey/login/start", { status: 200, json: { ceremony_id: "test-ceremony", challenge: { publicKey: { challenge: "Y2hhbGxlbmdl" } }, expires_at: "2099-01-01T00:00:00Z" } });
    let named: unknown;
    await mockRoute(page, "post", "/api/v1/access/ops/holders", request => {
      named = request.postDataJSON();
      return { status: 200, json: { ...ops, holders: [me, { ...me, account_id: id(2), display_name: "Next Holder" }] } };
    });
    await page.addInitScript(() => {
      class Credential {
        static isConditionalMediationAvailable = async () => false;
        static parseRequestOptionsFromJSON = (options: unknown) => options;
        static parseCreationOptionsFromJSON = (options: unknown) => options;
        toJSON() { return { id: "credential" }; }
      }
      Object.defineProperty(window, "PublicKeyCredential", { configurable: true, value: Credential });
      Object.defineProperty(navigator.credentials, "get", { configurable: true, value: async () => new Credential() });
    });

    await page.goto("/people");
    const card = page.getByRole("main");
    await expect(card).toContainText(t("accounts.ops.handover"));
    await expect(page.getByRole("navigation")).toHaveCount(0);
    await fits(page, `owner-handover-${width}`);
    await expectAxe(page, `owner handover ${width}`);
    if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/handover-${width}.png` });

    await card.getByRole("button", { name: t("account.opsSecurity.handoverPick") }).click();
    await page.getByRole("option", { name: /Next Holder/ }).click();
    await expect(card).toContainText(t("account.opsSecurity.designateConsequence", { name: "Next Holder" }));
    if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/handover-chosen-${width}.png` });
    await card.getByRole("button", { name: t("account.opsSecurity.designateCommit") }).click();
    await expect(card).toContainText(t("accounts.ops.handover.done", { name: "Next Holder" }));
    expect(named).toMatchObject({ account_id: id(2) });
    if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/handover-done-${width}.png` });
    await expect(page.getByRole("button", { name: t("shell.logout") })).toBeVisible();
  });
}

// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { expectAxe, fits } from "../a11y";
import { screens } from "../states/registry";
import { failure } from "./fixtures";
import { mockScreen } from "./screen";

test.beforeAll(() => loadCatalog("ko"));

const primary = /\bbtn--primary\b/;

/** Opens the offer on an approval that waits for the link; `staff` is how many the list holds, or how its read fails. */
async function openOffer(page: Page, staff: number | { status: 403 | 500; code: string }) {
  const mock = await mockScreen(page, screens[0], "empty");
  await page.route(url => url.pathname === "/api/v1/approvals/approval-1", route => route.fulfill({ json: {
    id: "approval-1", box: "pending", title: "December pay", summary: "December pay", document_no: "AP-2026-001",
    source: { key: "org_change", label: "Payroll" }, status: { key: "IN_APPROVAL" },
    requested_at: "2026-11-03T01:00:00Z", facts: [], route: [], body: [],
    viewer: { kind: "org_change", id: "change-1" }, revision: 1, fingerprint: "document-r1",
    consequence: "", opinion_max: 0, my_actions: { kind: "none" }, decision_refusal: "org_change.refuse.identity_unbound",
  } }));
  await page.route("**/api/v1/users/me/own-record", route => route.fulfill({ json: { offered: true } }));
  await page.route(url => url.pathname === "/api/v1/employees", route => route.fulfill(typeof staff === "number"
    ? { json: { items: [], total: staff, offset: 0, limit: 1, next_cursor: null } }
    : { status: staff.status, json: failure(staff.code) }));
  await page.goto("/approvals/approval-1");
  await page.getByRole("button", { name: t("people.linkMine.title"), exact: true }).click();
  const register = page.getByRole("button", { name: t("uiOverrideSheet.stepUp", { action: t("people.linkMine.create") }), exact: true });
  // The name is asked: an account's own name may be its role's.
  const name = page.getByRole("textbox", { name: t("people.linkMine.name") });
  await expect(name).toHaveValue("");
  await expect(register).toBeDisabled();
  await name.fill("Hajun Yun");
  await expect(register).toBeEnabled();
  return { mock, register, find: page.getByRole("link", { name: t("people.linkMine.find"), exact: true }) };
}

for (const width of [1440, 390]) test(`finding one's record comes before a new one at ${width}px`, async ({ page }, info) => {
  await page.setViewportSize({ width, height: 900 });
  const { mock, register, find } = await openOffer(page, 1);
  await expect(find).toHaveClass(primary);
  await expect(find).toHaveAttribute("href", "/people");
  await expect(register).not.toHaveClass(primary);
  // First for the keyboard too.
  await find.focus();
  await page.keyboard.press("Tab");
  await expect(register).toBeFocused();
  // Beside the document the card is narrow: the press still says all of what it does.
  expect(await register.evaluate(button => button.scrollWidth - button.clientWidth)).toBe(0);
  if (width === 390) await fits(page, "own record offer");
  await page.screenshot({ path: info.outputPath(`own-record-offer-${width}.png`), fullPage: true });
  await expectAxe(page, "own record offer");
  expect(mock.unexpected).toEqual([]);
});

for (const refused of [{ status: 403, code: "forbidden" }, { status: 500, code: "internal" }] as const) test(`a staff list that answers ${refused.status} may hold people: finding stays first`, async ({ page }) => {
  const { register, find } = await openOffer(page, refused);
  await expect(find).toHaveClass(primary);
  await expect(register).not.toHaveClass(primary);
});

test("an empty staff list offers the registration alone", async ({ page }) => {
  const { register, find } = await openOffer(page, 0);
  await expect(register).toHaveClass(primary);
  await expect(find).toHaveCount(0);
});

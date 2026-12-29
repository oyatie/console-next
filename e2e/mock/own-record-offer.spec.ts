// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { expectAxe, fits } from "../a11y";
import { screens } from "../states/registry";
import { id, user } from "./fixtures";
import { mockScreen } from "./screen";

test.beforeAll(() => loadCatalog("ko"));

const people = (names: string[]) => names.map((name, i) => ({ id: id(700 + i), name, employee_number: `E-${i + 1}`, company: "Hanbit", org_unit: "Office" }));
const create = () => t("uiOverrideSheet.stepUp", { action: t("people.linkMine.create") });

/** Opens the offer on an approval that waits for the link; `names` is the staff list, which answers a search as the server does. */
async function openOffer(page: Page, names: string[]) {
  const mock = await mockScreen(page, screens[0], "empty");
  await page.route(url => url.pathname === "/api/v1/approvals/approval-1", route => route.fulfill({ json: {
    id: "approval-1", box: "pending", title: "December pay", summary: "December pay", document_no: "AP-2026-001",
    source: { key: "org_change", label: "Payroll" }, status: { key: "IN_APPROVAL" },
    requested_at: "2026-11-03T01:00:00Z", facts: [], route: [], body: [],
    viewer: { kind: "org_change", id: "change-1" }, revision: 1, fingerprint: "document-r1",
    consequence: "", opinion_max: 0, my_actions: { kind: "none" }, decision_refusal: "org_change.refuse.identity_unbound",
  } }));
  await page.route("**/api/v1/users/me/own-record", route => route.fulfill({ json: { offered: true } }));
  await page.route(url => url.pathname === "/api/v1/employees", route => {
    const query = new URL(route.request().url()).searchParams, limit = Number(query.get("limit"));
    const items = people(names).filter(person => person.name.includes(query.get("search") ?? ""));
    return route.fulfill({ json: { items: items.slice(0, limit), total: items.length, offset: 0, limit, next_cursor: null } });
  });
  await page.goto("/approvals/approval-1");
  await page.getByRole("button", { name: t("people.linkMine.title"), exact: true }).click();
  await expect(page.getByRole("button", { name: create(), exact: true })).toBeVisible();
  return mock;
}
const find = (page: Page) => page.getByRole("link", { name: t("people.linkMine.find"), exact: true });
const primary = /\bbtn--primary\b/;

for (const width of [1440, 390]) test(`the record with the account's name is the main way at ${width}px`, async ({ page }, info) => {
  await page.setViewportSize({ width, height: 900 });
  const mock = await openOffer(page, ["Bora Park", user.display_name!, `${user.display_name} Jr.`]);
  await expect(find(page)).toHaveClass(primary);
  await expect(find(page)).toHaveAttribute("href", `/people/${id(701)}?tab=access`);
  const register = page.getByRole("button", { name: create(), exact: true });
  await expect(register).not.toHaveClass(primary);
  // The one on the list is named where the second record would be made, and nobody whose name only begins alike.
  const name = page.getByRole("textbox", { name: t("people.linkMine.name") });
  await expect(name).toHaveAccessibleDescription(t("people.linkMine.same", { people: `${user.display_name} · E-2 · Hanbit · Office` }));
  // The main way comes first, for the eye and for the keyboard.
  await find(page).focus();
  await page.keyboard.press("Tab");
  await expect(register).toBeFocused();
  // Beside the document the card is narrow: the press still says all of what it does.
  expect(await register.evaluate(button => button.scrollWidth - button.clientWidth)).toBe(0);
  if (width === 390) await fits(page, "own record offer");
  await page.screenshot({ path: info.outputPath(`own-record-offer-${width}.png`), fullPage: true });
  await expectAxe(page, "own record offer");
  expect(mock.unexpected).toEqual([]);
});

test("several of the name lead to the list of just them", async ({ page }) => {
  await openOffer(page, [user.display_name!, user.display_name!, "Bora Park"]);
  await expect(find(page)).toHaveAttribute("href", `/people?ids=${encodeURIComponent(`${id(700)},${id(701)}`)}&status=all`);
  await expect(page.getByRole("textbox", { name: t("people.linkMine.name") })).toHaveAccessibleDescription(/E-1.*E-2/);
});

test("nobody of the name leads to the whole list, and a typed name is compared before a second record is made", async ({ page }) => {
  await openOffer(page, ["Bora Park"]);
  await expect(find(page)).toHaveClass(primary);
  await expect(find(page)).toHaveAttribute("href", "/people");
  const name = page.getByRole("textbox", { name: t("people.linkMine.name") });
  await expect(name).toHaveAccessibleDescription("");
  await name.fill("Bora Park");
  await expect(name).toHaveAccessibleDescription(t("people.linkMine.same", { people: "Bora Park · E-1 · Hanbit · Office" }));
  await expect(find(page)).toHaveAttribute("href", `/people/${id(700)}?tab=access`);
});

test("an empty staff list offers the registration alone", async ({ page }) => {
  await openOffer(page, []);
  await expect(page.getByRole("button", { name: create(), exact: true })).toHaveClass(primary);
  await expect(find(page)).toHaveCount(0);
});

// SPDX-License-Identifier: LicenseRef-Proprietary
import { loadCatalog, t } from "@console/i18n";
import { expect, test } from "@playwright/test";
import { bootKo } from "../packages/i18n/src/catalogs/boot";
import { expectAccessible } from "./a11y";
import { virtualAuthenticator } from "./auth";
import { acceptConsent, go, newContext } from "./flows";
import { chooseWorkbook, confirmImportColumns, people, rosterWorkbook } from "./helpers/import";
import { tenantInSetup } from "./setup-flows";

test.beforeAll(() => loadCatalog("ko"));

// The first morning of a company: the list comes in, everybody gets a slip, and somebody without a passkey signs in on
// their own phone, by the wrong button and with a letter read wrong.
test("a loaded list leads to a slip for everybody, and a slip with the date of birth opens the person's own pages", { tag: ["@access", "@regression"] }, async ({ browser }) => {
  test.setTimeout(300_000);
  const { admin } = await tenantInSetup(browser, "slips", "Synthetic Bakery", false, "Main site");
  const [first, second, third] = people("SL", 3, ["Production"], ["Main site"]);
  await go(admin, "/people/import");
  await chooseWorkbook(admin, "staff.xlsx", await rosterWorkbook([{ name: "Staff", rows: [first!, second!, third!] }]));
  await admin.getByRole("button", { name: t("import.preview"), exact: true }).click();
  await confirmImportColumns(admin);
  await admin.getByRole("button", { name: t("import.dryRun"), exact: true }).click();
  await admin.getByRole("button", { name: t("import.apply", { insert: 3, update: 0 }), exact: true }).click();
  await expect(admin.getByRole("heading", { name: t("import.done.title") })).toBeVisible({ timeout: 60_000 });

  await admin.getByRole("link", { name: t("setup.fix.hand_out_logins"), exact: true }).click();
  const ask = admin.getByRole("dialog", { name: t("accounts.logins.title", { count: 3 }) });
  await expect(ask).toBeVisible();
  await expectAccessible(admin, "codes for many: the question");
  await admin.locator("#people-logins").click();
  const codes = admin.getByRole("dialog", { name: t("accounts.logins.made", { count: 3 }), exact: true });
  await expect(codes).toBeVisible();
  await expectAccessible(admin, "codes for many: the result");
  // A print that ends at once takes the slips off the page again.
  await admin.evaluate(() => { window.print = () => undefined; });
  await codes.getByRole("button", { name: t("accounts.logins.print") }).click();
  const slip = admin.locator("[data-print-only] article").filter({ hasText: first!.name });
  const paper = (await slip.textContent())!;
  const code = /[0-9A-Z]{5}-[0-9A-Z]{5}/.exec(paper)![0];
  expect(paper).not.toContain(first!.birth.slice(2).replaceAll("-", ""));

  const phone = await (await newContext(browser)).newPage();
  await virtualAuthenticator(phone);
  // The link somebody sent them, opened before there is a login on this phone.
  await phone.goto("/account/privacy");
  await phone.getByRole("textbox", { name: bootKo["auth.login.id"], exact: true }).fill(/[a-z0-9.]+@[a-z0-9-]+/.exec(paper)![0]);
  await phone.getByRole("button", { name: bootKo["auth.login.continue"], exact: true }).click();
  const box = phone.getByRole("textbox", { name: bootKo["auth.login.code"], exact: true });
  await expect(box).toBeFocused();
  // Read off paper: a zero as the letter O, a one as the letter I.
  await box.fill(code.replaceAll("0", "o").replaceAll("1", "i"));
  await phone.getByRole("button", { name: bootKo["auth.login.submitCode"], exact: true }).click();
  const birth = phone.getByRole("textbox", { name: bootKo["auth.login.birth"], exact: true });
  await expect(birth).toBeFocused();
  await expectAccessible(phone, "sign-in: the code and the date of birth");
  await birth.fill("000000");
  await birth.press("Enter");
  await expect(phone.getByRole("alert")).toContainText(bootKo["auth.login.codeOrBirthRejected"]);
  await expect(phone.getByRole("main")).not.toContainText("Synthetic Bakery");
  await birth.fill(first!.birth.slice(2).replaceAll("-", ""));
  await birth.press("Enter");
  await expect(phone.getByRole("main")).toContainText("Synthetic Bakery");
  await acceptConsent(phone);
  await phone.getByRole("button", { name: bootKo["auth.setup.register"], exact: true }).click();
  await expect(phone).toHaveURL(/\/account\/privacy$/);
  await expect(phone.getByRole("main")).toBeVisible();

  await codes.getByRole("button", { name: t("uiSheet.close") }).last().click();
  await go(admin, "/people?bulk=logins");
  await admin.locator("#people-logins").click();
  // The same press again leaves out whoever signed in or holds a slip; renewing the slips is asked for by their number.
  await expect(admin.getByRole("dialog")).toContainText(`${t("accounts.logins.left.SIGNED_IN")} ${t("common.headcount", { count: 1 })}`);
  await admin.getByRole("button", { name: t("accounts.logins.renew", { count: 2 }) }).click();
  await expect(admin.getByRole("dialog", { name: t("accounts.logins.made", { count: 2 }), exact: true })).toBeVisible();
});

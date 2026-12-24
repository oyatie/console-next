// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import type { components } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { expectAxe, fits } from "../a11y";
import { lifecycleSheetScreens } from "../states/lifecycle-sheets";
import { screens } from "../states/registry";
import { alienRrn, rrn } from "../helpers/import-layouts";
import { AT, authz, checklist, failure, id, user } from "./fixtures";
import { mockLifecycleSheets, moveDetail } from "./lifecycle-sheets";
import { mockRoute } from "./route";
import { mockScreen } from "./screen";

test.beforeAll(() => loadCatalog("ko"));

// Synthetic numbers as the field shows them, and their digits: a foreigner's (7th digit 5, with its check digit) and a citizen's.
const FOREIGNER = alienRrn("1985-03-15", 5, 23456), CITIZEN = rrn("1990-01-01", 1, 23456), MISTYPED = alienRrn("1986-04-20", 6, 23456);
const digits = (n: string) => n.replace("-", "");
const FIRST = "Nguyen Van An", SECOND = "Tran Thi Binh";
const saved = (name: string, n: number) => t("register.saved", { name, number: `UI-900${n}` });

for (const width of [1440, 390]) {
  // The desktop page keeps the 7th digit on out of view and says the birth date under the number; the sheet has a field for it.
  const desk = width >= 1024;
  const seen = (n: string) => (desk ? `${n.slice(0, 8)}${"●".repeat(Math.max(0, n.length - 8))}` : n);
  test(`the register sheet records a typed number once the person exists, and a number not recorded stays in view (${width}px)`, async ({ page }, info) => {
    await page.setViewportSize({ width, height: 900 });
    await page.addInitScript(() => Object.defineProperty(navigator.credentials, "get", { configurable: true, value: async () => ({ toJSON: () => ({ id: "mock-passkey-credential" }) }) }));
    const fixture = await mockScreen(page, screens[1], "populated");
    await mockLifecycleSheets(page, lifecycleSheetScreens[0]);
    await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: { account_id: user.id, is_ops: true, phase: "SETUP", as_of: AT, entries: [] } });
    await mockRoute(page, "get", "/api/v1/onboarding/checklist", { status: 200, json: { ...checklist, phase: "SETUP" } });
    const created: Record<string, unknown>[] = [];
    await mockRoute(page, "post", "/api/v1/employees", request => {
      const body = request.postDataJSON() as { name: string };
      created.push(body);
      return { status: 201, json: { ...moveDetail, employee: { ...moveDetail.employee, id: id(5000 + created.length), name: body.name, employee_number: `UI-900${created.length}` } } };
    });
    await mockRoute(page, "post", "/api/v1/auth/passkey/step-up/start", request => ({
      status: 200,
      json: { ceremony_id: "register-number-ceremony", challenge: { publicKey: { challenge: "Y2hhbGxlbmdl" } }, expires_at: "2099-01-01T00:00:00Z", binding: (request.postDataJSON() as { binding: never }).binding },
    }));
    const recorded: { id: string; rrn: string; boundTo: string }[] = [];
    await mockRoute(page, "put", "/api/v1/employees/{id}/rrn", request => {
      const employee = new URL(request.url()).pathname.split("/").at(-2)!;
      const body = request.postDataJSON() as { rrn: string; step_up: { binding: { object_id: string } } };
      recorded.push({ id: employee, rrn: body.rrn, boundTo: body.step_up.binding.object_id });
      return recorded.length === 1 ? { status: 409, json: failure("rrn_in_use") } : { status: 201, json: { employee_id: employee, recorded: true, masked: "••••••-•••••••", source: "FORM" as const } };
    });

    await page.goto("/people/new");
    const sheet = page.getByRole(desk ? "region" : "dialog", { name: t("register.title"), exact: true });
    const hire = sheet.getByRole("textbox", { name: new RegExp(`^${t("register.hire")}`) });
    const submit = sheet.getByRole("button", { name: t("register.run.submit"), exact: true });
    await sheet.getByRole("textbox", { name: new RegExp(`^${t("register.name")}`) }).fill(FIRST);
    // Before the 7th digit the field reads as either number; the 7th names the kind, and a whole number fills the birth date.
    await sheet.getByRole("textbox", { name: new RegExp(`^${t("register.rrn")}`) }).fill(digits(FOREIGNER).slice(0, 6));
    const number = sheet.getByRole("textbox", { name: new RegExp(`^${t("register.rrn")}`) });
    await number.pressSequentially(digits(FOREIGNER).slice(6, 7));
    const foreign = sheet.getByRole("textbox", { name: new RegExp(`^${t("enum.idType.ARC")}`) });
    await expect(foreign).toHaveValue(FOREIGNER.slice(0, 8));
    await foreign.pressSequentially(digits(FOREIGNER).slice(7));
    await expect(foreign).toHaveValue(seen(FOREIGNER));
    const birth = sheet.getByRole("textbox", { name: new RegExp(`^${t("register.birth")}`) });
    const expectBorn = (date: string) => desk ? expect(sheet.getByText(new RegExp(`^${date} · `))).toBeVisible() : expect(birth).toHaveValue(`${date.replaceAll("-", ". ")}.`);
    await expectBorn("1985-03-15");
    // Retyped from empty, the number passes through part numbers; the date it filled still follows it, there and back.
    for (const [typed, born] of [[MISTYPED, "1986-04-20"], [FOREIGNER, "1985-03-15"]] as const) {
      await foreign.press("ControlOrMeta+a");
      await foreign.press("Backspace");
      await number.pressSequentially(digits(typed));
      await expect(foreign).toHaveValue(seen(typed));
      await expectBorn(born);
    }
    await hire.fill(AT.slice(0, 10));
    await page.screenshot({ path: info.outputPath("filled.png") });
    await submit.click();

    // The person is registered with the kind only; the number goes afterwards, bound to the new id, and is refused here.
    await expect(sheet.getByRole("status").filter({ hasText: saved(FIRST, 1) })).toBeVisible();
    expect(created[0]).toMatchObject({ name: FIRST, id_type: "ARC", birth_date: "1985-03-15" });
    expect(JSON.stringify(created[0])).not.toContain(digits(FOREIGNER).slice(6));
    expect(recorded).toEqual([{ id: id(5001), rrn: digits(FOREIGNER), boundTo: id(5001) }]);
    const missed = t("register.rrn.missed", { kind: t("enum.idType.ARC"), reason: t("register.rrn.inUse") });
    await expect(sheet.getByRole("status").filter({ hasText: saved(FIRST, 1) })).toContainText(missed);
    // In setup the form goes on to the next person, with the number and birth date cleared.
    await expect(sheet.getByRole("textbox", { name: new RegExp(`^${t("register.rrn")}`) })).toHaveValue("");
    if (!desk) await expect(birth).toHaveValue("");

    await sheet.getByRole("textbox", { name: new RegExp(`^${t("register.name")}`) }).fill(SECOND);
    await sheet.getByRole("textbox", { name: new RegExp(`^${t("register.rrn")}`) }).fill(CITIZEN);
    // The label for either number starts with the citizen's words, so its absence is what shows the kind was named.
    await expect(sheet.getByRole("textbox", { name: new RegExp(`^${t("register.rrn")}`) })).toHaveCount(0);
    await expect(sheet.getByRole("textbox", { name: new RegExp(`^${t("enum.idType.RRN")}`) })).toHaveValue(seen(CITIZEN));
    await hire.fill(AT.slice(0, 10));
    await submit.click();
    await expect(sheet.getByRole("status").filter({ hasText: saved(SECOND, 2) })).toBeVisible();
    // The first person's birth date is not carried over: this one is the second number's own.
    expect(created[1]).toMatchObject({ name: SECOND, id_type: "RRN", birth_date: "1990-01-01" });
    expect(recorded[1]).toEqual({ id: id(5002), rrn: digits(CITIZEN), boundTo: id(5002) });
    // Recorded: the receipt names no number (only a number not recorded is named).
    await expect(sheet.getByRole("status").filter({ hasText: saved(SECOND, 2) })).not.toContainText(t("enum.idType.RRN"));
    // The earlier person's number that was not recorded is still in view, counted under the newest receipt, with the way
    // to the people missing a number.
    const earlier = sheet.getByRole("status").filter({ hasText: t("register.rrn.missedEarlier", { n: 1 }) });
    await expect(earlier.getByRole("link", { name: t("dataHealth.title") })).toHaveAttribute("href", "/people/data-health");
    const open = sheet.getByRole("status").filter({ hasText: saved(SECOND, 2) }).getByRole("link", { name: t("register.openRecord") });
    await expect(open).toHaveAttribute("href", `/people/${id(5002)}`);
    // The link is drawn in the receipt's own colour, not the page's ink on the receipt's ink.
    expect(await open.evaluate((el) => getComputedStyle(el).color !== getComputedStyle(el.parentElement!).backgroundColor)).toBe(true);
    await page.screenshot({ path: info.outputPath("second.png") });
    await fits(page, `register number ${width}`);
    await expectAxe(page, `register number ${width}`);

    // Closed, the sheet leaves both receipts on the roster: the number not recorded and the way to the card stay.
    const close = desk ? sheet.getByRole("button", { name: t("common.cancel"), exact: true }) : sheet.getByRole("button", { name: t("uiSheet.close"), exact: true }).last();
    await close.click();
    // After a registration the sheet may still ask once before closing (as it does without a number); that is not this spec's subject.
    await sheet.getByRole("status").filter({ hasText: t(desk ? "register.unsaved" : "composer.unsaved") }).waitFor({ timeout: 2000 }).then(() => close.click(), () => undefined);
    await expect(sheet).toBeHidden();
    await expect(page.getByRole("status").filter({ hasText: saved(SECOND, 2) })).toBeVisible();
    const docked = page.getByRole("status").filter({ hasText: t("register.rrn.missedEarlier", { n: 1 }) });
    await expect(docked.getByRole("link", { name: t("dataHealth.title") })).toHaveAttribute("href", "/people/data-health");
    await page.screenshot({ path: info.outputPath("roster.png") });
    await fits(page, `register number roster ${width}`);
    expect(fixture.unexpected).toEqual([]);
  });
}

test("someone without the tenant-wide directory grant is not offered the number, so no passkey is asked for a record the server refuses", async ({ page }) => {
  const fixture = await mockScreen(page, screens[1], "populated");
  await mockLifecycleSheets(page, lifecycleSheetScreens[0]);
  const grant = (feature: string, orgWide: boolean) => ({ feature, permission: "allow" as const, branch_scope: { kind: "all" as const }, org_wide: orgWide, scoped: !orgWide });
  await mockRoute(page, "get", "/api/v1/me/authz", { status: 200, json: { ...authz, capabilities: [...authz.capabilities, grant("excel_download", true), grant("employee_directory_manage", false)] } });
  // The effective access read holds an HR role over one legal entity only, as the server Cedar-checks it: the directory's
  // view and edit, and the org view the register screen reads, all at that one entity.
  const entry = (domain: "hr_basic" | "org", level: "view" | "edit"): components["schemas"]["AccessEffectiveEntry"] => ({ level, domain, enforcement: "ENFORCED", role_name_ko: "HR", role_id: user.id, grant_id: user.id, valid_from: AT, caveats: [],
    scope: { kind: "LEGAL_ENTITY", node_id: user.id, node_name: "Synthetic Entity", include_descendants: true } });
  await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: { account_id: user.id, is_ops: false, phase: "OPERATING", as_of: AT,
    entries: [entry("hr_basic", "view"), entry("hr_basic", "edit"), entry("org", "view")] } });
  await page.goto("/people");
  // The roster's export is switched on by the same grants answer, so once it shows the sheet reads that answer from the start.
  await expect(page.getByRole("main").getByRole("button", { name: t("roster.export"), exact: true })).toBeVisible();
  await page.getByRole("main").getByRole("link", { name: t("people.register"), exact: true }).first().click();
  const sheet = page.getByRole("region", { name: t("register.title"), exact: true });
  await expect(sheet.getByRole("textbox", { name: new RegExp(`^${t("register.name")}`) })).toBeVisible();
  await expect(sheet.getByRole("textbox", { name: new RegExp(`^${t("register.rrn")}`) })).toHaveCount(0);
  expect(fixture.unexpected).toEqual([]);
});

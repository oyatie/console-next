// SPDX-License-Identifier: LicenseRef-Proprietary
// /people/new on a desktop: a page with the coming hires, one person's rows, the duplicate question beside them and the
// foot that says what is missing. Below 1024 px the registration sheet over the roster stays (register-number.spec.ts).
import { expect, test, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import type { components } from "@console/api/schema";
import { todayKst } from "../../apps/web/src/lib/pure/today";
import { expectAxe, fits } from "../a11y";
import { rrn } from "../helpers/import-layouts";
import { barControl } from "../shell";
import { shot } from "../shots";
import { clearShifts, expectStable, recordShifts } from "../stability";
import { AT, authz, failure, id, user } from "./fixtures";
import { setupConsoleSaeonPeople } from "./people-saeon";
import { mockRoute } from "./route";
import { SAEON_EXITED_ID, SAEON_HERO_ID, saeonAdminUser, saeonEmployeeDetail, saeonFilterEmployees, saeonLegalEntities, saeonOrgStructure, saeonOrgUnits, saeonReasonCodes } from "./saeon";

type AccessEntry = components["schemas"]["AccessEffectiveEntry"];
let fixture: Awaited<ReturnType<typeof setupConsoleSaeonPeople>>;
test.beforeAll(() => loadCatalog("ko"));
test.afterEach(() => expect(fixture.unexpected).toEqual([]));

const NUMBER = rrn("1996-08-14", 2, 45678), DIGITS = NUMBER.replace("-", "");
const NAME = "Han Seoyun", SECOND = "Jung Hana";
// A raise every January, as from 2026 to 2027: the page names next year's floor whenever this runs.
const hourlyIn = (year: number) => 10320 + (year - 2026) * 380, floorIn = (year: number) => hourlyIn(year) * 209;
const LONG = "Maximiliana Alexandrovna Konstantinopolskaya-Featherstonehaugh";

/**
 * `ops`: an account that may edit access too. `onFile`: whom the server takes the hero's namesake for. `access`: the only
 * grants the account holds. `late`: what the page's own reads wait for.
 */
async function desk(page: Page, width: number, { theme = "light", ops = false, onFile = [SAEON_HERO_ID], access, late }: { theme?: "light" | "dark"; ops?: boolean; onFile?: string[]; access?: AccessEntry[]; late?: Promise<unknown> } = {}) {
  await page.setViewportSize({ width, height: 900 });
  fixture = await setupConsoleSaeonPeople(page, { theme });
  const created: { name: string; body: Record<string, unknown> }[] = [];
  const [base] = saeonFilterEmployees(new URLSearchParams("status=PRE_HIRE")).items;
  const people = Array.from({ length: 26 }, (_, i) => ({
    ...base!, id: id(9500 + i), name: i === 3 ? LONG : `Coming ${i + 1}`, employee_number: `${10900 + i}`,
    hire_date: `2026-12-${String(24 + Math.floor(i / 4)).padStart(2, "0")}`,
  }));
  await mockRoute(page, "get", "/api/v1/employees", async req => {
    const params = new URL(req.url()).searchParams;
    if (params.get("status") !== "PRE_HIRE") return { status: 200, json: saeonFilterEmployees(params) };
    await late;
    const just = created.map((c, i) => ({ ...base!, id: id(9600 + i), name: c.name, employee_number: `1094${i}`, hire_date: "2026-12-28" }));
    const items = [...people, ...just].sort((a, b) => a.hire_date.localeCompare(b.hire_date));
    return { status: 200, json: { items: items.slice(0, 23), total: items.length, limit: 50, offset: 0, next_cursor: null } };
  });
  await mockRoute(page, "get", "/api/v1/employee-number-rules", async () => (await late, { status: 200, json: [{ scope_kind: "TENANT" as const, scope_id: "00000000-0000-4000-8000-000000000001", prefix: "", width: 5, next_number: "10942" }] }));
  await mockRoute(page, "get", "/api/v1/hr/minimum-wage", async req => {
    await late;
    const on = new URL(req.url()).searchParams.get("on")!;
    return { status: 200, json: { on, hourly_won: hourlyIn(Number(on.slice(0, 4))), floor_won: floorIn(Number(on.slice(0, 4))), pay_unit: "MONTHLY" as const, instrument: { name_ko: "Synthetic notice", promulgation_ko: "", url: "https://example.invalid", enforced_on: `${on.slice(0, 4)}-01-01` } } };
  });
  await mockRoute(page, "get", "/api/v1/reason-codes", req => {
    const domain = new URL(req.url()).searchParams.get("domain") ?? "";
    return { status: 200, json: { domain, items: [{ ...saeonReasonCodes("rrn_reveal")[0]!, domain, code: "OTHER", label_ko: "Other", label_en: "Other", requires_note: true, system: true }] } };
  });
  // A place takes a person once its workplace has the branch their leave routes to.
  await mockRoute(page, "get", "/api/v1/legal-entities", { status: 200, json: { items: saeonLegalEntities().items.map(e => ({ ...e, workplaces: e.workplaces.map(w => ({ ...w, default_branch_id: "00000000-0000-4000-8000-0000000000b1", placement_opens_on: "2018-01-01" })) })) } });
  const hero = saeonEmployeeDetail(SAEON_HERO_ID).employee;
  const sent: Record<string, unknown>[] = [];
  await mockRoute(page, "post", "/api/v1/employees", req => {
    const body = req.postDataJSON() as Record<string, unknown> & { name: string };
    sent.push(body);
    if (body.name === hero.name && !body.duplicate_override)
      return { status: 409, json: { ...failure("duplicate_candidate"), error: { ...failure("duplicate_candidate").error, refusals: onFile.map(who => {
        const e = saeonEmployeeDetail(who).employee;
        return { employee_id: e.id, status: e.status, employee_number: e.employee_number, name: hero.name, org_unit: e.org_unit, hire_date: e.hire_date, basis: "name_birth_date", ...(e.status === "EXITED" && { remedy: "rehire" }) };
      }) } } } as never;
    created.push({ name: body.name, body });
    return { status: 201, json: { ...saeonEmployeeDetail(SAEON_HERO_ID), warnings: [], employee: { ...hero, id: id(9600 + created.length - 1), name: body.name, employee_number: `1094${created.length - 1}` } } as never };
  });
  const numbers: unknown[] = [];
  await mockRoute(page, "post", "/api/v1/auth/passkey/step-up/start", req => ({
    status: 200, json: { ceremony_id: "register-desk", challenge: { publicKey: { challenge: "Y2hhbGxlbmdl" } }, expires_at: "2099-01-01T00:00:00Z", binding: (req.postDataJSON() as { binding: never }).binding },
  }));
  await mockRoute(page, "put", "/api/v1/employees/{id}/rrn", req => {
    numbers.push(req.postDataJSON());
    return { status: 201, json: { employee_id: hero.id, recorded: true, masked: "••••••-•••••••", source: "FORM" as const } };
  });
  if (ops || access) await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: { account_id: user.id, is_ops: ops, phase: "OPERATING", as_of: AT, entries: access ?? [] } });
  // Whoever may edit access in the whole company manages its logins too, and the page offers the invite by that.
  if (ops) await mockRoute(page, "get", "/api/v1/me/authz", { status: 200, json: { ...authz, capabilities: [...authz.capabilities, ...["employee_directory_manage", "user_manage"].map(feature => ({ feature, permission: "allow" as const, branch_scope: { kind: "all" as const }, org_wide: true, scoped: false }))] } });
  await page.goto("/people/new");
  const form = page.getByRole("region", { name: t("register.title"), exact: true });
  await expect(form.getByRole("textbox", { name: named("register.name") })).toBeFocused();
  return { form, sent, numbers, hero, receipt: form.getByRole("status").filter({ hasText: t("register.openRecord") }) };
}
/** A field by the start of its name, whose end is the required or optional mark. */
const named = (key: Parameters<typeof t>[0]) => new RegExp(`^${t(key).replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}`);
const number = (form: ReturnType<Page["getByRole"]>) => form.getByRole("textbox", { name: new RegExp(`^(${t("register.rrn")}|${t("enum.idType.RRN")})`) });

test("one person is registered from the keyboard alone, and the next one follows at once", async ({ page }) => {
  const { form, sent, numbers, receipt } = await desk(page, 1440);
  await page.keyboard.type(NAME);
  await page.keyboard.press("Tab");
  await page.keyboard.type(DIGITS);
  // Birth date and the 7th digit show; the rest stays hidden, and the number says the birth date and sex back.
  await expect(number(form)).toHaveValue(`${NUMBER.slice(0, 8)}●●●●●●`);
  await expect(form.getByText(`1996-08-14 · ${t("empCard.sex.FEMALE")}`)).toBeVisible();
  await page.keyboard.press("Tab"); // the show toggle
  await page.keyboard.press("Tab"); // where
  await page.keyboard.press("Tab"); // the unit
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  const hire = form.getByRole("textbox", { name: named("register.hire") });
  await page.keyboard.press("Tab");
  await expect(hire).toBeFocused();
  await page.keyboard.type("20270104");
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(receipt).toContainText(t("register.saved", { name: NAME, number: "10940" }));
  expect(sent).toHaveLength(1);
  expect(sent[0]).toMatchObject({ name: NAME, hire_date: "2027-01-04", birth_date: "1996-08-14" });
  expect(JSON.stringify(sent[0])).not.toContain(DIGITS.slice(6));
  expect(numbers).toHaveLength(1);
  // The next person starts empty at the name, on the same page.
  await expect(form.getByRole("textbox", { name: named("register.name") })).toBeFocused();
  await expect(number(form)).toHaveValue("");
  await expect(hire).toHaveValue("");
  await page.keyboard.type(SECOND);
  await expect(form.getByRole("textbox", { name: named("register.name") })).toHaveValue(SECOND);
  await expect(page).toHaveURL(/\/people\/new/);
});

test("the coming hires stand beside the form, the one just registered marked and the rest counted", async ({ page }) => {
  const { form } = await desk(page, 1440);
  const list = page.getByRole("region", { name: t("register.upcoming.title", { n: 26 }), exact: true });
  await expect(list.getByRole("row")).toHaveCount(24);
  await expect(list.getByText(t("register.upcoming.more", { n: 3 }))).toBeVisible();
  await expect(list.getByText(t("register.upcoming.just"))).toHaveCount(0);
  await page.keyboard.type(NAME);
  await form.getByRole("textbox", { name: named("register.hire") }).fill("2026-12-28");
  await form.getByRole("button", { name: t("register.run.submit"), exact: true }).click();
  await expect(page.getByRole("region", { name: t("register.upcoming.title", { n: 27 }), exact: true }).getByRole("row").filter({ hasText: NAME })).toContainText(t("register.upcoming.just"));
});

test("nothing missing is silent: the foot names the gaps, the first one takes the focus, and unsaved input asks once before leaving", async ({ page }) => {
  const { form, sent } = await desk(page, 1280);
  await expect(form.getByText(t("register.foot.todo", { n: 2, list: `${t("register.field.name")} · ${t("register.field.hire")}` }))).toBeVisible();
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(form.getByRole("textbox", { name: named("register.name") })).toBeFocused();
  await page.keyboard.type(NAME);
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(form.getByRole("textbox", { name: named("register.hire") })).toBeFocused();
  expect(sent).toEqual([]);
  // A gap in the folded rows opens them.
  await form.getByRole("button", { name: new RegExp(t("register.phone")) }).click();
  await form.getByRole("textbox", { name: named("facts.workEmail") }).fill("half@");
  await form.getByRole("button", { name: new RegExp(t("register.phone")) }).click();
  await form.getByRole("button", { name: t("register.run.submit"), exact: true }).click();
  await expect(form.getByText(t("facts.workEmail.invalid"))).toBeVisible();
  const cancel = form.getByRole("button", { name: t("common.cancel"), exact: true });
  await cancel.click();
  await expect(form.getByText(t("register.unsaved"))).toBeVisible();
  await expect(page).toHaveURL(/\/people\/new/);
  await cancel.click();
  await expect(page).toHaveURL(/\/people$/);
});

test("the pay says the monthly minimum wage and when it changes, and warns under it", async ({ page }) => {
  const { form } = await desk(page, 1440);
  const hire = form.getByRole("textbox", { name: named("register.hire") });
  await hire.fill("2026-12-28");
  await hire.press("Tab"); // The date counts once the field is left; until then the floor is today's.
  await expect(form.getByText(t("register.pay.floorNext", { won: 2156880, date: "2027-01-01", next: 2236300 }))).toBeVisible();
  const pay = form.getByRole("textbox", { name: named("register.pay") });
  await pay.fill("2000000");
  await expect(form.getByText(t("register.pay.below"), { exact: true })).toBeVisible();
  await pay.fill("2200000");
  await expect(form.getByText(t("register.pay.belowFrom", { date: "2027-01-01" }))).toBeVisible();
  // A daily worker has no monthly floor.
  await form.getByRole("combobox", { name: named("register.type") }).selectOption("DAILY");
  await expect(form.getByText(t("register.pay.belowFrom", { date: "2027-01-01" }))).toHaveCount(0);
});

test("a likely duplicate opens beside the form and takes the focus; a namesake is one answer", async ({ page }) => {
  const { form, sent, hero, receipt } = await desk(page, 1440);
  await page.keyboard.type(hero.name);
  await form.getByRole("textbox", { name: named("register.hire") }).fill("2026-12-28");
  await page.keyboard.press("ControlOrMeta+Enter");
  const answers = form.getByRole("radiogroup", { name: named("register.dup.choice") });
  await expect(answers.getByRole("radio").first()).toBeFocused();
  await expect(form.getByText(t("register.foot.todo", { n: 1, list: t("register.dup.choice") }))).toBeVisible();
  await answers.getByText(t("register.dup.otherLabel"), { exact: true }).click();
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(receipt).toContainText(hero.name);
  expect(sent.at(-1)!.duplicate_override).toEqual({ candidate_ids: [hero.id] });
  await expect(answers).toHaveCount(0);
});

test("whoever may edit access invites the person just registered from the receipt", async ({ page }) => {
  const { form, receipt } = await desk(page, 1440, { ops: true });
  await page.keyboard.type(NAME);
  await form.getByRole("textbox", { name: named("register.hire") }).fill("2026-12-28");
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(receipt).toContainText(NAME);
  await page.screenshot({ path: test.info().outputPath("receipt.png") });
  await receipt.getByRole("button", { name: t("people.account.invite"), exact: true }).click();
  await expect(page).toHaveURL(/view=accounts/);
  await expect(page).toHaveURL(/employee=/);
});

test("the head leads to the other ways to register and back to people", async ({ page }) => {
  await desk(page, 1024);
  const ways = page.getByRole("navigation", { name: t("register.mode.label"), exact: true });
  await expect(ways.getByRole("link", { name: t("register.mode.one"), exact: true })).toHaveAttribute("aria-current", "page");
  await expect(ways.getByRole("link", { name: t("register.mode.file"), exact: true })).toHaveAttribute("href", "/people/import");
  await page.getByRole("button", { name: t("register.close"), exact: true }).click();
  await expect(page).toHaveURL(/\/people$/);
});

// What is typed belongs to the person, not to the width it is typed at.
test("the page and the sheet share one form across the width where they change places", async ({ page }) => {
  const { form } = await desk(page, 1024);
  await page.keyboard.type(NAME);
  await page.setViewportSize({ width: 1023, height: 900 });
  const sheet = page.getByRole("dialog", { name: t("register.title"), exact: true });
  await expect(sheet.locator('input[name="name"]')).toHaveValue(NAME);
  await page.setViewportSize({ width: 1024, height: 900 });
  await expect(form.locator('input[name="name"]')).toHaveValue(NAME);
});

for (const width of [1440, 1280, 1024]) for (const theme of ["light", "dark"] as const)
  test(`the page fits and reads at ${width}px in ${theme}, with the question open too`, async ({ page }) => {
    const { form, hero, receipt } = await desk(page, width, { theme });
    await expect(page.getByRole("region", { name: t("register.upcoming.title", { n: 26 }), exact: true }).getByRole("row")).toHaveCount(24);
    await fits(page, `register desk ${width}`);
    await shot(page, `register-desk-${width}-${theme}-empty`);
    await page.keyboard.type(width === 1280 ? LONG : NAME);
    await form.getByRole("textbox", { name: named("register.hire") }).fill("2026-12-28");
    await page.keyboard.press("ControlOrMeta+Enter");
    await expect(receipt).toBeVisible();
    await expect(form.getByRole("textbox", { name: named("register.name") })).toBeFocused();
    await page.keyboard.type(hero.name);
    await number(form).fill(DIGITS);
    await form.getByRole("button", { name: t("register.place.open"), exact: true }).click();
    await page.getByRole("listbox").getByRole("option").nth(3).click();
    await form.getByRole("textbox", { name: named("register.hire") }).fill("2026-12-28");
    await form.getByRole("combobox", { name: named("register.type") }).selectOption("CONTRACT");
    await form.getByRole("textbox", { name: named("register.pay") }).fill("3200000");
    await fits(page, `register desk filled ${width}`);
    await shot(page, `register-desk-${width}-${theme}-filled`);
    await page.keyboard.press("ControlOrMeta+Enter");
    await form.getByText(t("register.dup.otherLabel"), { exact: true }).click();
    await fits(page, `register desk duplicate ${width}`);
    // Every pane keeps its content inside itself.
    expect(await form.evaluate(root => [root, ...root.querySelectorAll<HTMLElement>("div, section")].filter(el => el.scrollWidth > el.clientWidth + 1 && getComputedStyle(el).overflowX !== "visible" && el.clientWidth > 1).map(el => `${el.className}: ${el.scrollWidth} > ${el.clientWidth}`))).toEqual([]);
    await shot(page, `register-desk-${width}-${theme}-duplicate`);
    await expectAxe(page, `register desk ${width} ${theme}`);
  });

test("a link around the form asks once before it drops what is typed, and asks nothing when nothing is", async ({ page }) => {
  const { form, receipt } = await desk(page, 1440);
  const name = form.getByRole("textbox", { name: named("register.name") }), warning = form.getByText(t("register.unsaved"));
  await page.keyboard.type(SECOND);
  await form.getByRole("textbox", { name: named("register.hire") }).fill("2026-12-28");
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(name).toBeFocused();
  await page.keyboard.type(NAME);
  const main = page.getByRole("main");
  const ways = [
    receipt.getByRole("link", { name: t("register.openRecord"), exact: true }),
    main.getByRole("link", { name: "Coming 1", exact: true }),
    main.getByRole("link", { name: t("people.title"), exact: true }).first(),
    main.getByRole("link", { name: t("register.mode.run"), exact: true }),
    page.getByRole("navigation").getByRole("link", { name: t("shell.link.attendance"), exact: true }).first(),
  ];
  for (const [i, way] of ways.entries()) {
    await way.click();
    await expect(warning).toBeVisible();
    await expect(page).toHaveURL(/\/people\/new$/);
    if (!i) await shot(page, "register-desk-1440-unsaved");
    // Typing on takes the warning back, so the next link asks again.
    await name.press("End");
    await page.keyboard.type("a");
    await expect(warning).toHaveCount(0);
  }
  await expect(name).toHaveValue(`${NAME}${"a".repeat(ways.length)}`);
  await ways[3]!.click();
  await ways[3]!.click();
  await expect(page).toHaveURL(/\/people\/run$/);
  // Nothing typed, nothing to ask.
  await page.getByRole("navigation", { name: t("register.mode.label"), exact: true }).getByRole("link", { name: t("register.mode.one"), exact: true }).click();
  await expect(name).toBeFocused();
  await ways[1]!.click();
  await expect(page).toHaveURL(new RegExp(`/people/${id(9500)}`));
});

test("what became of a lost registration opens at once", async ({ page }) => {
  const { form } = await desk(page, 1440);
  await page.route("**/api/v1/employees", route => route.request().method() === "POST" ? route.fulfill({ status: 500, json: failure("internal") }) : route.fallback());
  await page.keyboard.type(NAME);
  await form.getByRole("textbox", { name: named("register.hire") }).fill("2026-12-28");
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(form.getByRole("button", { name: t("requestOutcome.check"), exact: true })).toBeFocused();
  await mockRoute(page, "get", "/api/v1/requests/{key}", { status: 404, json: failure("request_not_found") });
  await form.getByRole("link", { name: t("requestOutcome.open"), exact: true }).click();
  await expect(page).toHaveURL(/\/requests\//);
});

test("closing the page's own tab asks once, and keeps the tabs beside it either way", async ({ page }) => {
  const key = `console.tabs.${JSON.stringify(["00000000-0000-4000-8000-000000000002", saeonAdminUser().id])}`;
  const tabs = [{ id: "pinned-home", href: "/", label: t("shell.link.todo"), pinned: true }, { id: "roster", href: "/people", label: t("shellRoutes.peopleRoster") }, { id: "new", href: "/people/new", label: t("register.title") }];
  await page.addInitScript(([key, value]) => { localStorage.setItem(key!, value!); }, [key, JSON.stringify(tabs)]);
  const { form } = await desk(page, 1440);
  const strip = page.getByRole("navigation", { name: t("shell.tabs.label"), exact: true }), close = strip.getByRole("button", { name: t("shell.tabs.closeOne", { name: t("register.title") }), exact: true });
  const links = strip.getByRole("link");
  await expect(links).toHaveCount(3);
  const before = await links.allTextContents();
  await page.keyboard.type(NAME);
  await close.click();
  await expect(form.getByText(t("register.unsaved"))).toBeVisible();
  await expect(page).toHaveURL(/\/people\/new$/);
  expect(await links.allTextContents()).toEqual(before);
  await close.click();
  await expect(page).toHaveURL(/\/people$/);
  await expect(links).toHaveText(before.slice(0, 2));
});

// The session has ended by then: a page held behind it would be typed in to no end.
test("signing out never waits for what is typed", async ({ page }) => {
  const { form } = await desk(page, 1440);
  await page.route("**/api/v1/auth/logout", route => route.fulfill({ status: 204 }));
  await page.keyboard.type(NAME);
  await (await barControl(page, bar => bar.getByRole("button", { name: t("shell.logout"), exact: true }))).click();
  await expect(form).toHaveCount(0);
});

test("Back asks once and then goes, and Forward returns to an empty form", async ({ page }) => {
  await desk(page, 1440);
  await page.getByRole("button", { name: t("register.close"), exact: true }).click();
  await expect(page).toHaveURL(/\/people$/);
  await page.getByRole("main").getByRole("link", { name: t("people.register"), exact: true }).first().click();
  const form = page.getByRole("region", { name: t("register.title"), exact: true }), name = form.getByRole("textbox", { name: named("register.name") });
  await expect(name).toBeFocused();
  await page.keyboard.type(NAME);
  await page.goBack();
  await expect(form.getByText(t("register.unsaved"))).toBeVisible();
  await expect(page).toHaveURL(/\/people\/new$/);
  await expect(name).toHaveValue(NAME);
  await page.goBack();
  await expect(page).toHaveURL(/\/people$/);
  await expect(form).toHaveCount(0);
  await page.goForward();
  await expect(page).toHaveURL(/\/people\/new$/);
  await expect(name).toBeFocused();
  await expect(name).toHaveValue("");
});

const SEVERAL = [
  { opens: "whoever left, shown first", who: SAEON_EXITED_ID, answer: () => t("register.dup.rehireLabel"), at: `/people/${SAEON_EXITED_ID}\\?act=rehire$` },
  { opens: "the other one once it is shown", who: SAEON_HERO_ID, answer: (number: string) => t("register.dup.sameLabel", { number }), at: `/people/${SAEON_HERO_ID}$` },
];
for (const [i, { opens, who, answer, at }] of SEVERAL.entries())
  test(`with several people on file the question says so without a number, and an answer opens ${opens}`, async ({ page }) => {
    const { form, hero, sent } = await desk(page, 1440, { onFile: [SAEON_HERO_ID, SAEON_EXITED_ID] });
    const { employee_number } = saeonEmployeeDetail(who).employee;
    await page.keyboard.type(hero.name);
    await form.getByRole("textbox", { name: named("register.hire") }).fill("2026-12-28");
    await page.keyboard.press("ControlOrMeta+Enter");
    const others = form.getByRole("group", { name: t("register.dup.several"), exact: true }).getByRole("button");
    await expect(others).toHaveCount(2);
    if (i) await others.filter({ hasText: new RegExp(`^${employee_number}`) }).click();
    else {
      await fits(page, "register desk several candidates");
      await shot(page, "register-desk-1440-several-candidates");
      await expectAxe(page, "register desk several candidates");
    }
    await expect(form.getByRole("columnheader", { name: t("register.dup.col.theirs", { name: hero.name, number: employee_number! }), exact: true })).toBeVisible();
    // Rehiring is offered only for whoever left.
    await expect(form.getByText(t("register.dup.rehireLabel"), { exact: true })).toHaveCount(i ? 0 : 1);
    await form.getByText(answer(employee_number!), { exact: true }).click();
    await page.keyboard.press("ControlOrMeta+Enter");
    await expect(page).toHaveURL(new RegExp(at));
    expect(sent).toHaveLength(1);
  });

test("a cancelled passkey keeps the person, says the number is missing and never registers twice", async ({ page }) => {
  const { form, sent, numbers, receipt } = await desk(page, 1440);
  await page.evaluate(() => sessionStorage.setItem("cancel-passkey", "1"));
  await page.keyboard.type(NAME);
  await number(form).fill(DIGITS);
  await form.getByRole("textbox", { name: named("register.hire") }).fill("2026-12-28");
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(receipt).toContainText(t("register.rrn.missed", { kind: t("enum.idType.RRN"), reason: t("register.rrn.cancelled") }));
  await expect(form.getByRole("textbox", { name: named("register.name") })).toBeFocused();
  await expect(number(form)).toHaveValue("");
  expect(sent).toHaveLength(1);
  expect(numbers).toHaveLength(0);
});

test("whoever registers for one workplace sees that place alone, gives the birth date and is asked for no number", async ({ page }) => {
  const entity = saeonLegalEntities().items[0]!, workplace = entity.workplaces[0]!;
  const entry = (domain: "hr_basic" | "org", level: "view" | "edit"): AccessEntry => ({ level, domain, enforcement: "ENFORCED", role_name_ko: "HR", role_id: user.id, grant_id: user.id, valid_from: AT, caveats: [],
    scope: { kind: "WORKPLACE", node_id: workplace.id, node_name: workplace.current!.name, include_descendants: true } });
  const { form, sent, receipt } = await desk(page, 1440, { access: [entry("hr_basic", "view"), entry("hr_basic", "edit"), entry("org", "view")] });
  // The server answers each read with what the grant covers.
  const root = saeonOrgStructure().entities[0]!, site = root.children!.find(child => child.id === workplace.id)!;
  const units = saeonOrgUnits().filter(unit => unit.id === site.id || ("parentId" in unit && unit.parentId === site.id));
  await mockRoute(page, "get", "/api/v1/org-units", { status: 200, json: { items: units } });
  await mockRoute(page, "get", "/api/v1/org-structure", { status: 200, json: { ...saeonOrgStructure(), entities: [{ ...root, children: [site] }] } });
  await mockRoute(page, "get", "/api/v1/legal-entities", { status: 200, json: { items: [{ ...entity, workplaces: [{ ...workplace, default_branch_id: "00000000-0000-4000-8000-0000000000b1", placement_opens_on: "2018-01-01" }] }] } });
  await page.reload();
  await expect(form.getByRole("textbox", { name: named("register.name") })).toBeFocused();
  await expect(number(form)).toHaveCount(0);
  await expect(form.getByText(t("register.where.none"), { exact: true })).toHaveCount(0);
  await page.keyboard.type(NAME);
  await form.getByRole("textbox", { name: named("register.birth") }).fill("1996-08-14");
  await form.getByRole("button", { name: t("register.place.open"), exact: true }).click();
  await expect(page.getByRole("listbox").getByRole("option")).toHaveCount(units.length);
  await page.getByRole("listbox").getByRole("option").first().click();
  await form.getByRole("textbox", { name: named("register.hire") }).fill("2026-12-28");
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(receipt).toContainText(NAME);
  expect(sent).toHaveLength(1);
  expect(sent[0]).toMatchObject({ birth_date: "1996-08-14", workplace_id: workplace.id, legal_entity_id: entity.id });
  expect(sent[0]).not.toHaveProperty("id_type");
});

for (const width of [1440, 1024])
  test(`the page holds still as its reads land and as an answered question is sent at ${width}px`, async ({ page }) => {
    await page.addInitScript(recordShifts);
    const reads = Promise.withResolvers<void>(), saving = Promise.withResolvers<void>();
    const { form, hero } = await desk(page, width, { late: reads.promise });
    const pay = form.getByRole("textbox", { name: named("register.pay") });
    const drawn = await pay.boundingBox();
    reads.resolve();
    await expect(page.getByRole("region", { name: t("register.upcoming.title", { n: 26 }), exact: true })).toBeVisible();
    const year = Number(todayKst().slice(0, 4));
    await expect(form.getByText(t("register.pay.floorNext", { won: floorIn(year), date: `${year + 1}-01-01`, next: floorIn(year + 1) }))).toBeVisible();
    await expectStable(page, `register desk loading ${width}`);
    expect(await pay.boundingBox()).toEqual(drawn);

    await page.keyboard.type(hero.name);
    await form.getByRole("textbox", { name: named("register.hire") }).fill("2026-12-28");
    await page.keyboard.press("ControlOrMeta+Enter");
    await form.getByText(t("register.dup.otherLabel"), { exact: true }).click();
    await page.route("**/api/v1/employees", async route => { if (route.request().method() === "POST") await saving.promise; await route.fallback(); });
    const asked = await pay.boundingBox();
    await page.keyboard.press("ControlOrMeta+Enter");
    await expect(form.getByRole("button", { name: t("register.run.submit"), exact: true })).toBeDisabled();
    await expect(form.getByRole("radiogroup", { name: named("register.dup.choice") })).toBeVisible();
    expect(await pay.boundingBox()).toEqual(asked);
    await page.evaluate(clearShifts);
    saving.resolve();
    await expect(form.getByRole("radiogroup", { name: named("register.dup.choice") })).toHaveCount(0);
  });

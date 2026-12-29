// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { commitLabel } from "../apps/web/src/ui/composer/actions";
import { go, kstDate, option, shownDate } from "./flows";
import { apiOf, bearerOf } from "./helpers/api";
import { ARA, lastMonth, PEOPLE, words } from "./helpers/first-month";
import { chooseWorkbook, confirmImportColumns } from "./helpers/import";
import { titled, workbook } from "./helpers/import-layouts";
import { reasonChip } from "./helpers/lifecycle";
import { openTenant } from "./helpers/tenant";
import { openHistory } from "./record";
import { answer, finishWorkplace, HEAD_OFFICE, REGISTRATION_FIXTURES, startOperations, typeAddress, wizardBrn, workplaceSheet } from "./setup-flows";
import { fillDate, sheet } from "./sheet";

// A company that starts with its people alone and enters its legal entity and workplace later still pays them the whole
// month before: they are placed from their hire date, and a placement taken back leaves no place behind.
test("people placed after operations start belong there from their hire date and are all in last month's payroll", { tag: ["@hr", "@payroll", "@regression"] }, async ({ browser }) => {
  test.setTimeout(420_000);
  await loadCatalog("ko");
  const admin = await openTenant(browser, "lateplace", "Late Place Co");
  const api = apiOf(admin, bearerOf(admin));
  const read = async <T>(path: string) => (await (await api(path)).json()) as T;
  const unplaced = async () => (await read<{ count: number }>("/employees/import/unplaced?limit=1")).count;
  type Placement = { valid_from: string; workplace_id: string | null };
  const placements = async (id: string) => (await read<{ items: Placement[] }>(`/employment-assignments?employee_id=${id}`)).items;

  await go(admin, "/people/import");
  await chooseWorkbook(admin, "staff.xlsx", await workbook([titled("Staff", "Staff list", PEOPLE.map((p) => ({ ...p, unit: "" })))]));
  await admin.getByRole("button", { name: t("import.preview"), exact: true }).click();
  await confirmImportColumns(admin);
  await admin.getByRole("button", { name: t("import.dryRun"), exact: true }).click();
  await admin.getByRole("button", { name: t("import.apply", { insert: 3, update: 0 }), exact: true }).click();
  await expect(admin.getByRole("heading", { name: t("import.done.title") })).toBeVisible({ timeout: 60_000 });
  await startOperations(admin);
  const ids = Object.fromEntries((await read<{ items: { id: string; name: string }[] }>("/employees?limit=10")).items.map((p) => [p.name, p.id]));
  expect(await unplaced()).toBe(3);

  // The legal entity with what it needs to be saved: when it was founded is not asked.
  await go(admin, "/org/entities/new");
  await option(admin, t("entityCreate.kind.label"), t("enum.bizKind.CORPORATION")).click();
  await admin.getByRole("main").getByRole("textbox", { name: t("entityCreate.field.corpName") }).fill("Late Place Co");
  await admin.getByRole("button", { name: t("entityCreate.foot.next"), exact: true }).click();
  await wizardBrn(admin).fill(REGISTRATION_FIXTURES.primary.brn);
  for (const [field, value] of [["crn", REGISTRATION_FIXTURES.primary.crn], ["representative", "Dana Owner"]] as const)
    await admin.getByRole("main").getByRole("textbox", { name: t(`entityCreate.field.${field}`) }).fill(value);
  await typeAddress(admin, t("entityCreate.field.businessAddress"), HEAD_OFFICE.road, HEAD_OFFICE.zip);
  const sameOffice = admin.getByRole("main").getByRole("checkbox", { name: t("entityCreate.field.headOfficeSame") });
  await sameOffice.press("Space");
  await expect(sameOffice).toBeChecked();
  await admin.getByRole("button", { name: t("entityCreate.foot.saveHere"), exact: true }).click();
  await admin.waitForURL(/\/org\/entities\/[0-9a-f-]{36}$/);
  const entity = new URL(admin.url()).pathname;

  // Its first workplace: nobody guesses its opening date, and the form says what the date decides.
  await go(admin, `${entity}/workplaces/new`, true);
  const form = workplaceSheet(admin);
  await form.getByRole("textbox", { name: t("workplace.field.name") }).fill("Main Site");
  await expect(form.getByRole("textbox", { name: words(t("workplace.field.openedOn")) })).toHaveValue("");
  await fillDate(form, "2020-03-02", t("workplace.field.openedOn"));
  await typeAddress(admin, t("workplace.create.address"), HEAD_OFFICE.road, HEAD_OFFICE.zip);
  await finishWorkplace(admin, "Main Site");

  // Without the date the company was founded, its people could start today at the earliest: said before anything is recorded.
  const site = admin.getByRole("button", { name: t("unplaced.target.toSite"), exact: true });
  const everybody = async (n: number) => {
    await go(admin, "/people/unplaced");
    await admin.getByRole("button", { name: t("unplaced.selectAll", { n }), exact: true }).click();
    await expect(site).toBeEnabled();
  };
  const late = admin.getByText(t("unplaced.opensLater", { site: "Main Site", date: shownDate(kstDate()), n: 3 }), { exact: true });
  await everybody(3);
  await expect(late).toBeVisible();
  await go(admin, entity);
  const field = t("entityRecord.field.incorporatedOn");
  const enter = t("uiRecordActions.of", { field, verb: t("composer.verb.enter") });
  await admin.getByRole("button", { name: enter, exact: true }).click();
  const founded = admin.getByRole("dialog", { name: enter, exact: true });
  await fillDate(founded, "2020-03-02", field);
  await founded.getByRole("button", { name: t("composer.verb.enter"), exact: true }).click();
  await expect(founded).toBeHidden();

  const place = async (n: number) => {
    await everybody(n);
    await expect(late).toHaveCount(0);
    const written = answer(admin, "POST", /\/employees\/lifecycle-events\/bulk$/);
    await site.click();
    expect((await written).status()).toBeLessThan(300);
    await expect.poll(unplaced).toBe(0);
  };
  await place(3);
  for (const p of PEOPLE) expect(await placements(ids[p.name]!), p.name).toEqual([expect.objectContaining({ valid_from: p.hired, workplace_id: expect.any(String) })]);

  // Taking one of these placements back leaves that person with no place, and in the queue again.
  await go(admin, `/people/${ids[ARA.name]}`);
  await openHistory(admin);
  await admin.getByRole("region", { name: t("people.employee.history") }).getByRole("button", { name: t("person.history.rescind"), exact: true }).click();
  const action = t("lifecycle.title.TRANSFER");
  const rescind = sheet(admin, t("lifecycle.rescind.title", { action }));
  await reasonChip(rescind, t("reason.lifecycle_cancel.PLAN_WITHDRAWN"), t("lifecycle.rescind.reason")).click();
  await rescind.getByRole("button", { name: commitLabel({ kind: "TRANSFER", mode: "revoke", count: 1 }), exact: true }).click();
  await expect(admin.getByRole("status").filter({ hasText: t("lifecycle.receipt.rescinded", { name: ARA.name, action }) })).toBeVisible();
  expect(await placements(ids[ARA.name]!)).toEqual([]);

  // Last month's payroll names who it leaves out, its link leads to that person, and once placed it holds everybody.
  const group = await api("/payroll/pay-groups", "POST", {
    legal_entity_id: entity.split("/").at(-1), name: "Monthly",
    pay_date_rule: { day: "LAST_DAY", month_offset: 0, non_business_day: "PREVIOUS" },
    base_period: { start_day: "FIRST", month_offset: -1 }, variable_period: { start_day: "FIRST", month_offset: -1 },
    proration: "CALENDAR_DAYS", channel: "ATTESTATION_ONLY", sensitive: false, pay_basis_allowed: ["MONTHLY"],
  });
  expect(group.status(), await group.text()).toBe(201);
  const run = async () => {
    await go(admin, "/payroll/runs/new");
    await admin.getByRole("radio", { name: /^Monthly/ }).press("Space");
    await admin.getByRole("radio", { name: t("payroll.create.kind.REGULAR") }).press("Space");
    await expect(admin.getByText(t("payroll.create.month"), { exact: true })).toBeVisible();
  };
  await run();
  await admin.getByRole("link", { name: t("payroll.create.leftOutCount", { count: 1 }), exact: true }).click();
  await expect(admin.getByRole("grid", { name: t("unplaced.title") }).getByRole("row").filter({ hasText: ARA.name })).toBeVisible();
  await place(1);
  await run();
  await expect(admin.getByText(t("payroll.create.leftOut"))).toHaveCount(0);
  const created = answer(admin, "POST", /^\/api\/v1\/payroll\/runs$/);
  await admin.getByRole("button", { name: t("payroll.create.submit"), exact: true }).click();
  expect((await created).status()).toBe(201);
  const stored = (await (await created).json()) as { id: string; variable_period_start: string };
  expect(stored.variable_period_start).toBe(`${lastMonth}-01`);
  await expect(admin).toHaveURL(new RegExp(`/payroll/runs/${stored.id}`));
  for (const p of PEOPLE) await expect(admin.getByRole("main")).toContainText(p.name);
});

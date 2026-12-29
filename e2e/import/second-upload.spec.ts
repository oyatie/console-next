// SPDX-License-Identifier: LicenseRef-Proprietary
// An updated sheet for people already on file, after go-live: the trial run says what it writes and what it leaves, the
// apply writes exactly that, and the result opens the appointment the changed departments need, filled in. Synthetic data.
import ExcelJS from "exceljs";
import { expect, test, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { expectAccessible } from "../a11y";
import { go } from "../flows";
import { staffedTenant } from "../setup-flows";
import { openTenant } from "../helpers/tenant";
import { fillDate, todayPreset } from "../sheet";
import { commitLabel } from "../../apps/web/src/ui/composer/actions";
import { apiOf, bearerOf } from "../helpers/api";
import { chooseWorkbook, confirmImportColumns } from "../helpers/import";
import { rowRrn } from "../helpers/import-layouts";
import { settled } from "../helpers/import-queue";

test.beforeAll(() => loadCatalog("ko"));

type Person = { number: string; name: string; unit: string; phone: string; position: string };
const COLUMNS = ["employee_number", "name", "hire_date", "rrn", "org_unit", "position", "phone"] as const;

const lines = (people: Person[]) => people.map((p) => [p.number, p.name, "2024-03-04", rowRrn({ number: p.number, name: p.name }), p.unit, p.position, p.phone]);

async function upload(admin: Page, file: string, rows: string[][], counts: { insert: number; update: number }, columns: readonly string[] = COLUMNS) {
  const wb = new ExcelJS.Workbook();
  const sheet = wb.addWorksheet("Roster");
  sheet.addRow(columns.map((target) => t(`import.target.${target}` as "import.target.name")));
  for (const row of rows) sheet.addRow(row);
  const again = admin.getByRole("link", { name: t("import.again"), exact: true });
  if (await again.isVisible()) await again.click();
  else await go(admin, "/people/import");
  await chooseWorkbook(admin, file, Buffer.from(await wb.xlsx.writeBuffer()));
  await admin.getByRole("button", { name: t("import.preview"), exact: true }).click();
  const read = await confirmImportColumns(admin);
  await admin.getByRole("button", { name: t("import.dryRun"), exact: true }).click();
  await settled(admin);
  const apply = admin.getByRole("button", { name: t("import.apply", counts), exact: true });
  await expect(apply).toBeEnabled();
  return { run: read!.run_id, apply: async () => {
    await apply.click();
    await expect(admin.getByRole("heading", { name: t("import.done.title") })).toBeVisible({ timeout: 60_000 });
  } };
}

test("a second upload writes a changed phone, names a changed department and title, and opens the appointment filled in", { tag: ["@hr"] }, async ({ browser }) => {
  test.setTimeout(300_000);
  const { admin } = await staffedTenant(browser, "secondup", "Second Upload Co");
  const api = apiOf(admin, bearerOf(admin));
  await go(admin, "/people");
  type Unit = { id: string; name: string; kind: string; parentId?: string | null };
  const { items: units } = (await (await api("/org-units")).json()) as { items: Unit[] };
  // The one department inside another one, and the one it sits in.
  const inside = (u: Unit) => units.find((p) => p.id === u.parentId && !["COMPANY", "SITE"].includes(p.kind));
  const team = units.find(inside)!;
  const from = inside(team)!;
  const ann = { number: "SU-0001", name: "Ann Mover", unit: from.name, phone: "010-1234-5678", position: "Staff" };
  const ben = { number: "SU-0002", name: "Ben Stayer", unit: from.name, phone: "010-2345-6789", position: "Staff" };
  await (await upload(admin, "roster.xlsx", lines([ann, ben]), { insert: 2, update: 0 })).apply();

  const changed = [{ ...ann, unit: `${from.name} > ${team.name}`, phone: "010-9999-0000" }, { ...ben, position: "Lead" }];
  const second = await upload(admin, "roster-later.xlsx", lines(changed), { insert: 0, update: 1 });
  const main = admin.getByRole("main");
  await expect(main.getByText("010-••••-5678").filter({ visible: true }).first()).toBeVisible();
  await expectAccessible(admin, "import: a second upload's trial run");
  await second.apply();

  // Opened later by its address, the result still names what it left.
  await go(admin, `/people/import?run=${second.run}`);
  const held = main.getByRole("region", { name: t("import.done.held", { count: 2 }) });
  await expect(held.getByRole("row", { name: new RegExp(ann.name) })).toContainText(team.name);
  await expect(held.getByRole("row", { name: new RegExp(ben.name) })).toContainText("Lead");
  await expect(held.getByRole("button", { name: t("importChanges.order.PROMOTE", { n: 1 }) })).toBeVisible();
  await expectAccessible(admin, "import: a second upload's result");
  await held.getByRole("button", { name: t("importChanges.order.TRANSFER", { n: 1 }) }).click();

  // The appointment holds the person and the department; the day and the reason are still asked.
  const sheet = admin.getByRole("dialog", { name: t("bulk.title") });
  await expect(sheet.getByLabel(t("bulk.paste.label"))).toHaveValue(new RegExp(`${ann.number}\t${from.name} › ${team.name}\t${ann.name}`));
  await expect(sheet.getByRole("grid")).toContainText(team.name);
  await todayPreset(sheet).click();
  await sheet.getByRole("radiogroup", { name: new RegExp(`^${t("lifecycle.reasonCode")}`) }).getByRole("radio").first().locator("xpath=ancestor::label[1]").click();
  await sheet.getByRole("textbox", { name: t("bulk.reason") }).fill("Moved in the updated sheet");
  await sheet.getByRole("button", { name: commitLabel({ kind: "TRANSFER", mode: "apply", count: 1 }), exact: true }).click();
  await expect(sheet).toBeHidden();
  await expect(admin.getByRole("row", { name: new RegExp(ann.name) })).toContainText(team.name);

  const { items } = (await (await api(`/employees?employee_number=${ann.number}`)).json()) as { items: { id: string; org_unit_id: string }[] };
  expect(items[0]!.org_unit_id).toBe(team.id);
  const detail = (await (await api(`/employees/${items[0]!.id}`)).json()) as { phone_e164: string };
  expect(detail.phone_e164).toMatch(/0000$/);
});

test("a legal entity, workplace and department filled in by a later upload place the people the first one left out", { tag: ["@hr"] }, async ({ browser }) => {
  test.setTimeout(240_000);
  const admin = await openTenant(browser, "laterplace", "Later Place Co");
  const api = apiOf(admin, bearerOf(admin));
  const columns = ["employee_number", "name", "hire_date", "rrn", "company", "workplace", "org_unit"];
  const cora = ["LP-0001", "Cora Later", "2024-03-04", rowRrn({ number: "LP-0001", name: "Cora Later" })];
  const place = ["Later Place Co", "North office", "Support"];
  await (await upload(admin, "roster.xlsx", [[...cora, "", "", ""]], { insert: 1, update: 0 }, columns)).apply();

  const second = await upload(admin, "roster-places.xlsx", [[...cora, ...place]], { insert: 0, update: 1 }, columns);
  const main = admin.getByRole("main");
  for (const name of place) await expect(main.getByText(name, { exact: true }).first()).toBeVisible();
  await expect(main.getByText(t("importChanges.placed"), { exact: true }).first()).toBeVisible();
  await second.apply();

  const { items } = (await (await api("/employees?employee_number=LP-0001")).json()) as { items: { id: string }[] };
  await go(admin, `/people/${items[0]!.id}`);
  for (const name of place) await expect(main.getByText(name, { exact: true }).first()).toBeVisible();
  const left = (await (await api("/employees/import/unplaced")).json()) as { count: number };
  expect(left.count).toBe(0);
});

test("the last day of somebody who had left is corrected on their record when a later sheet has another one", { tag: ["@hr"] }, async ({ browser }) => {
  test.setTimeout(240_000);
  const admin = await openTenant(browser, "laterexit", "Later Exit Co");
  const api = apiOf(admin, bearerOf(admin));
  const columns = ["employee_number", "name", "hire_date", "rrn", "job", "exit_date"];
  const line = (exit: string, job: string) => [["LE-0001", "Dana Former", "2024-03-04", rowRrn({ number: "LE-0001", name: "Dana Former" }), job, exit]];
  await (await upload(admin, "roster.xlsx", line("2026-06-30", "Welder"), { insert: 1, update: 0 }, columns)).apply();
  // The import leaves the day as it is and says so.
  await (await upload(admin, "roster-later.xlsx", line("2026-06-29", "Fitter"), { insert: 0, update: 1 }, columns)).apply();
  const held = admin.getByRole("region", { name: t("import.done.held", { count: 1 }) });
  const opened = admin.waitForEvent("popup");
  await held.getByRole("link", { name: /Dana Former/ }).click();
  const record = await opened;

  await record.getByRole("group", { name: t("empCard.verbs"), exact: true }).getByRole("button", { name: t("empCard.verb.correct"), exact: true }).click();
  const sheet = record.getByRole("dialog");
  await fillDate(sheet, "2026-06-29", t("empFix.field.exit_date"));
  await expect(sheet).toContainText(t("empFix.multi.change", { from: "2026-06-30", to: "2026-06-29" }));
  await expectAccessible(record, "people: the last day of a former employee corrected");
  await sheet.getByRole("button", { name: commitLabel({ kind: "profile", mode: "correct", count: 1 }), exact: true }).click();
  await expect(record.getByRole("status").filter({ hasText: t("empFix.done", { count: 1 }) })).toBeVisible();
  const { items } = (await (await api("/employees?employee_number=LE-0001")).json()) as { items: { exit_date: string; status: string }[] };
  expect(items[0]).toMatchObject({ exit_date: "2026-06-29", status: "EXITED" });
});

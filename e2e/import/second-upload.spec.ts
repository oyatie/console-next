// SPDX-License-Identifier: LicenseRef-Proprietary
// An updated sheet for people already on file, after go-live: the trial run says what it writes and what it leaves, the
// apply writes exactly that, and the result opens the appointment the changed departments need, filled in. Synthetic data.
import ExcelJS from "exceljs";
import { expect, test, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { expectAccessible } from "../a11y";
import { go } from "../flows";
import { staffedTenant } from "../setup-flows";
import { todayPreset } from "../sheet";
import { apiOf, bearerOf } from "../helpers/api";
import { chooseWorkbook, confirmImportColumns } from "../helpers/import";
import { rowRrn } from "../helpers/import-layouts";
import { settled } from "../helpers/import-queue";

test.beforeAll(() => loadCatalog("ko"));

type Person = { number: string; name: string; unit: string; phone: string; position: string };
const COLUMNS = ["employee_number", "name", "hire_date", "rrn", "org_unit", "position", "phone"] as const;

async function upload(admin: Page, file: string, people: Person[], counts: { insert: number; update: number }) {
  const wb = new ExcelJS.Workbook();
  const sheet = wb.addWorksheet("Roster");
  sheet.addRow(COLUMNS.map((target) => t(`import.target.${target}`)));
  for (const p of people) sheet.addRow([p.number, p.name, "2024-03-04", rowRrn({ number: p.number, name: p.name }), p.unit, p.position, p.phone]);
  await go(admin, "/people/import");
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
  await (await upload(admin, "roster.xlsx", [ann, ben], { insert: 2, update: 0 })).apply();

  const changed = [{ ...ann, unit: `${from.name} > ${team.name}`, phone: "010-9999-0000" }, { ...ben, position: "Lead" }];
  const second = await upload(admin, "roster-later.xlsx", changed, { insert: 0, update: 1 });
  const main = admin.getByRole("main");
  await expect(main.getByText("010-••••-5678").first()).toBeVisible();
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
  await sheet.getByRole("textbox", { name: new RegExp(`^${t("bulk.reason")}`) }).fill("Moved in the updated sheet");
  await sheet.getByRole("button", { name: new RegExp(`^${t("enum.lifecycleEvent.TRANSFER")} 1`) }).click();
  await expect(sheet).toBeHidden();
  await expect(admin.getByRole("row", { name: new RegExp(ann.name) })).toContainText(team.name);

  const { items } = (await (await api(`/employees?employee_number=${ann.number}`)).json()) as { items: { id: string; org_unit_id: string }[] };
  expect(items[0]!.org_unit_id).toBe(team.id);
  const trail = JSON.stringify(await (await api(`/employees/${items[0]!.id}/corrections`)).json());
  expect(trail).toContain("IMPORT_APPLY");
});

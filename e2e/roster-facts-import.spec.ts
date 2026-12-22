// SPDX-License-Identifier: LicenseRef-Proprietary
// Every roster fact column a client sends has a home: a made-up sheet titled with the fields' own labels maps itself, the
// dry run shows each fact (the personal email and the note by name alone), the apply lands them on the person, the record
// shows them, and one is edited in setup with no reason asked. Synthetic data only.
import ExcelJS from "exceljs";
import { expect, test, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import rules from "../packages/i18n/src/catalogs/import-restricted-headers.json" with { type: "json" };
import { rowRrn } from "./helpers/import-layouts";
import { go } from "./flows";
import { tenantInSetup } from "./setup-flows";

test.beforeAll(() => loadCatalog("ko"));

const FACTS = ["nationality", "residence_status", "first_hire_date", "leave_base_date", "leave_settlement_basis", "work_arrangement", "qualifications", "qualifications", "severance_interim_date"] as const;
const label = (target: (typeof FACTS)[number]) => (rules.fieldLabels as Record<string, string>)[target]!;
// Staged apart from the stored row: the form's own Korean labels.
const STAGED = ["personal_email", "register_note"] as const;
const NOTE = "Prefers night shifts";
// Read once the catalog is loaded (beforeAll), not at module load.
const header = () => [t("import.target.employee_number"), t("import.target.name"), t("import.target.hire_date"), t("import.target.rrn"),
  ...FACTS.map((target, at) => (target === "qualifications" ? `${label(target)}${at - 5}` : label(target))),
  ...STAGED.map((target) => rules.formLabels[target][0]!), rules.emergencyContactAliases.emergency_contacts[0]!];
const PERSON = { number: "RF-0001", name: "Van Nguyen" };
const CONTACT = { name: "Hana Lee", relation: "SPOUSE", phone: "010-1234-5678" };
const EMAIL = "van.nguyen@example.com";
const ROW = [PERSON.number, PERSON.name, "2024-03-04", rowRrn(PERSON), "Vietnam", "E-9", "2019-03-02", "2024-03-04", "FISCAL_YEAR", "ROTATION", "Forklift operator", "Welder", "2023-12-31", EMAIL, NOTE, `${CONTACT.name}/${CONTACT.relation}/${CONTACT.phone}`];
const LATER_NOTE = "Prefers day shifts";
const XLSX = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

async function workbook(row = ROW) {
  const wb = new ExcelJS.Workbook();
  const sheet = wb.addWorksheet("Roster");
  sheet.addRow(header());
  sheet.addRow(row);
  return Buffer.from(await wb.xlsx.writeBuffer());
}

/** The admin's own session token, read off the app's next API call. */
async function bearer(page: Page) {
  const call = page.waitForRequest((r) => r.url().includes("/api/v1/") && Boolean(r.headers().authorization));
  await go(page, "/people");
  return (await call).headers().authorization!;
}

type Column = { column: string; target: string | null };
type Planned = { employee_number?: string; outcome: string; facts?: { field: string; from?: string | null; to: string }[]; facts_unread?: string[]; staged_facts?: string[] };

test("roster facts import onto the record and edit in setup without a reason", { tag: "@hr" }, async ({ browser }) => {
  test.setTimeout(240_000);
  const { admin } = await tenantInSetup(browser, "rosterfacts", "Roster Facts Co");
  const headers = { authorization: await bearer(admin) };
  const call = async <T>(path: string, body: object, method: "post" | "get" = "post"): Promise<T> => {
    const res = await admin.request[method](path, { headers, timeout: 60_000, ...body });
    expect(res.status(), `${path}: ${await res.text()}`).toBe(200);
    return (await res.json()) as T;
  };
  const file = { name: "roster-facts.xlsx", mimeType: XLSX, buffer: await workbook() };

  // The sheet maps itself: each fact column to its field, both numbered qualification columns to the one list.
  const read = await call<{ run_id: string; sheets: { columns?: Column[] }[] }>("/api/v1/employees/import/preview", { multipart: { file } });
  const targets = (read.sheets[0]!.columns ?? []).map((c) => c.target);
  expect(targets.slice(4)).toEqual([...FACTS, ...STAGED, "emergency_contacts"]);
  const columns = Object.fromEntries((read.sheets[0]!.columns ?? []).map((c) => [c.column, c.target]));

  // Confirmed as read; the dry run shows every fact the person comes in with.
  const { run_id } = await call<{ run_id: string }>("/api/v1/employees/import/preview", { multipart: { file, mapping: JSON.stringify({ sheets: { Roster: { header_row: 1, columns } } }) } });
  const plan = await call<{ dry_run_digest: string; rows: Planned[] }>(`/api/v1/employees/import/${run_id}/dry-run`, { data: { decisions: {} } });
  const row = plan.rows.find((r) => r.employee_number === PERSON.number)!;
  expect(row.outcome).toBe("insert");
  expect(row.facts_unread ?? []).toEqual([]);
  expect(Object.fromEntries((row.facts ?? []).map((f) => [f.field, f.to]))).toEqual({
    nationality: "VN", residence_status: "E-9", first_hire_date: "2019-03-02", leave_base_date: "2024-03-04",
    leave_settlement_basis: "FISCAL_YEAR", work_arrangement: "ROTATION", qualifications: "[\"Forklift operator\",\"Welder\"]",
    severance_interim_date: "2023-12-31", register_note: NOTE,
  });
  expect(row.staged_facts).toEqual(["emergency_contacts", ...STAGED]);
  expect(JSON.stringify(plan)).not.toContain(EMAIL);
  const report = await call<{ inserted: number }>(`/api/v1/employees/import/${run_id}/apply`, { data: { dry_run_digest: plan.dry_run_digest } });
  expect(report.inserted).toBe(1);

  // The record shows the facts.
  const list = await call<{ items: { id: string; employee_number?: string }[] }>(`/api/v1/employees?search=${PERSON.number}`, {}, "get");
  const id = list.items.find((e) => e.employee_number === PERSON.number)!.id;
  await go(admin, `/people/${id}`);
  const main = admin.getByRole("main");
  await expect(main.getByText("Forklift operator, Welder", { exact: true })).toBeVisible();
  // The record writes a day as the app's date format does (ISO in this build).
  await expect(main.getByText("2019-03-02", { exact: true })).toBeVisible();
  await expect(main.getByText(t("attendancePatterns.kind.ROTATION"), { exact: true })).toBeVisible();
  await expect(main.getByText(t("rosterFacts.leaveBasis.FISCAL_YEAR"), { exact: true })).toBeVisible();
  await expect(main.getByText(NOTE, { exact: true })).toBeVisible();
  // The emergency contact waits for the employee: recorded unconfirmed, shown in the record's unconfirmed style.
  const contacts = await call<{ emergency_contacts: { name: string; relation: string; contact_notified: boolean }[] }>(`/api/v1/employees/${id}/personal-facts`, {}, "get");
  expect(contacts.emergency_contacts.map(({ name, relation, contact_notified }) => ({ name, relation, contact_notified }))).toEqual([{ name: CONTACT.name, relation: CONTACT.relation, contact_notified: false }]);
  await expect(main.getByText(t("empContact.notice.unconfirmed")).first()).toBeVisible();
  const facts = await call<{ residence_status: string; residence_statuses: { code: string; label_ko: string }[] }>(`/api/v1/employees/${id}/personal-facts`, {}, "get");
  const status = facts.residence_statuses.find((s) => s.code === facts.residence_status)!;
  await expect(main.getByText(`${status.label_ko} · ${status.code}`, { exact: true })).toBeVisible();

  // One fact edited in setup: the quick edit saves at once, no reason asked.
  const qualifications = t("rosterFacts.qualifications");
  await main.getByRole("button", { name: t("uiRecord.markOf", { field: qualifications, mark: t("uiRecord.edit") }), exact: true }).click();
  const input = main.getByRole("textbox", { name: qualifications, exact: true });
  await input.fill("Forklift operator, Welder, Electrician");
  // Intercept the write unchanged so Chromium includes its body in the request event.
  const path = `/api/v1/employees/${id}`;
  await admin.route(path, (route) => route.continue(), { times: 1 });
  const saved = admin.waitForResponse((r) => r.request().method() === "PATCH" && new URL(r.url()).pathname === path);
  await input.press("Enter");
  const response = await saved;
  expect(response.status(), await response.text()).toBe(200);
  // The user enters no reason. The quick editor records its fixed ledger code.
  const correction = response.request().postDataJSON();
  expect(correction).toMatchObject({ reason_code: "QUICK_EDIT" });
  expect(correction.note).toBeUndefined();
  await expect(main.getByText("Forklift operator, Welder, Electrician", { exact: true })).toBeVisible();
  const after = await call<{ qualifications: string[] }>(`/api/v1/employees/${id}/personal-facts`, {}, "get");
  expect(after.qualifications).toEqual(["Forklift operator", "Welder", "Electrician"]);

  // A later file with another note: the dry run shows the note's before and after.
  const later = { name: "roster-facts-later.xlsx", mimeType: XLSX, buffer: await workbook([...ROW.slice(0, -2), LATER_NOTE, ROW.at(-1)!]) };
  const again = await call<{ run_id: string }>("/api/v1/employees/import/preview", { multipart: { file: later, mapping: JSON.stringify({ sheets: { Roster: { header_row: 1, columns } } }) } });
  const replan = await call<{ rows: Planned[] }>(`/api/v1/employees/import/${again.run_id}/dry-run`, { data: { decisions: {} } });
  const changed = replan.rows.find((r) => r.employee_number === PERSON.number)!;
  expect(changed.facts?.find((f) => f.field === "register_note")).toEqual({ field: "register_note", from: NOTE, to: LATER_NOTE });
});

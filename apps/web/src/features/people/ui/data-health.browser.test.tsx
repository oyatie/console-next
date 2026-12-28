// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect as element } from "@playwright/test";
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { t } from "@console/i18n";
import { fmtMonth } from "@console/i18n/format";
import { JOB, NAMES, VISA, WAGE, id, listed, startDataHealth, visaName } from "./data-health-test-helpers";

let dh: Awaited<ReturnType<typeof startDataHealth>>;
beforeAll(async () => { dh = await startDataHealth("data-health"); }, 120_000);
afterAll(() => dh?.close(), 60_000);
beforeEach(() => dh.reset());

test("filling a detail records it at once and brings up the next person, then the next detail", async () => {
  await dh.open();
  await dh.act(visaName(), listed(2)).click();
  await element(dh.person(1)).toBeVisible();
  const choice = dh.pane().getByRole("combobox", { name: visaName() });
  await element(choice).toBeFocused();
  await choice.selectOption("E-9");
  await dh.save().click();

  // The next person is up with the same detail to fill, the keyboard already in it and nothing carried over.
  await element(dh.person(2)).toBeVisible();
  await element(choice).toBeFocused();
  await element(choice).toHaveValue("");
  await choice.selectOption("E-9");
  await dh.save().click();

  // That detail is done: the pane goes on to the one after it.
  await element(dh.person(3)).toBeVisible();
  await element(dh.grid()).not.toContainText(visaName());
  await dh.pane().getByRole("textbox").fill("Welding");
  await dh.save().click();
  await element(dh.pane()).toHaveCount(0);
  await element(dh.page.getByText(t("dataHealth.list.empty"))).toBeVisible();
  expect(dh.now.sent).toEqual([
    { person: 1, changes: { residence_status: "E-9" } },
    { person: 2, changes: { residence_status: "E-9" } },
    { person: 3, changes: { job: "Welding" } },
  ]);
}, 60_000);

test("a saved detail is read again on the filing list and Home", async () => {
  await dh.open();
  const reads = (path: string) => dh.now.asked.filter((url) => url.pathname === path).length;
  await dh.act(visaName(), listed(2)).click();
  await dh.pane().getByRole("combobox", { name: visaName() }).selectOption("E-9");
  const before = { filings: reads("/api/v1/statutory/insurance-filings"), home: reads("/api/v1/me/action-inbox") };
  await dh.save().click();
  await element(dh.person(2)).toBeVisible();
  await expect.poll(() => reads("/api/v1/statutory/insurance-filings")).toBeGreaterThan(before.filings);
  await expect.poll(() => reads("/api/v1/me/action-inbox")).toBeGreaterThan(before.home);
}, 60_000);

test("the next person can be opened without filling this one, and a row selected to look at keeps the focus", async () => {
  await dh.open();
  await dh.grid().getByRole("row", { name: new RegExp(NAMES[1]!) }).click();
  await element(dh.person(1)).toBeVisible();
  await element(dh.pane().getByRole("combobox")).toBeVisible();
  await element(dh.pane().getByRole("combobox")).not.toBeFocused();
  await dh.next().click();
  await element(dh.person(2)).toBeVisible();
  await element(dh.pane().getByRole("combobox")).toBeFocused();
  expect(dh.now.sent).toEqual([]);
}, 60_000);

const dataHealthReads = () => dh.now.asked.filter((url) => url.pathname === "/api/v1/hr/people/data-health" && !url.searchParams.has("employee_id"));

test("a step and a status are asked of the server, the last step stays, and clearing brings everything back", async () => {
  await dh.open();
  await dh.rail().getByRole("checkbox", { name: t("dataHealth.step.ENROLMENT") }).uncheck();
  await expect.poll(() => dataHealthReads().at(-1)?.searchParams.get("steps")).toBe("ATTENDANCE_CUTOFF,PAYDAY,CONTRACT_END,REGISTER,RECORD");
  await element(dh.grid()).not.toContainText(visaName());
  await element(dh.grid()).toContainText(t("dataHealth.field.job"));
  for (const step of ["ATTENDANCE_CUTOFF", "PAYDAY", "CONTRACT_END", "RECORD"] as const) await dh.rail().getByRole("checkbox", { name: t(`dataHealth.step.${step}`) }).uncheck();
  await dh.rail().getByRole("checkbox", { name: t("dataHealth.step.REGISTER") }).click();
  await element(dh.rail().getByRole("checkbox", { name: t("dataHealth.step.REGISTER") })).toBeChecked();
  await dh.rail().getByRole("checkbox", { name: t("enum.employeeStatus.ON_LEAVE") }).uncheck();
  await expect.poll(() => dataHealthReads().at(-1)?.searchParams.get("status")).toBe("ACTIVE,PRE_HIRE");
  await dh.rail().getByRole("button", { name: t("dataHealth.rail.clear") }).click();
  await element(dh.grid()).toContainText(visaName());
  await element(dh.rail().getByRole("checkbox", { name: t("enum.employeeStatus.ON_LEAVE") })).toBeChecked();
}, 60_000);

test("a figure keeps its own group of the list", async () => {
  await dh.open();
  await dh.figure("undated").click();
  await element(dh.grid()).not.toContainText(visaName());
  await element(dh.grid()).toContainText(t("dataHealth.list.register"));
  await dh.figure("overdue").click();
  await element(dh.page.getByText(t("dataHealth.list.empty"))).toBeVisible();
  await dh.figure("overdue").click();
  await element(dh.grid()).toContainText(visaName());
}, 60_000);

test("whoever may not record a detail is offered nothing to fill, for that person alone", async () => {
  await dh.open({ mine: [2], gaps: [VISA, { ...JOB, who: [1] }] });
  await element(dh.act(t("dataHealth.field.job"), listed(1))).toBeVisible();
  await element(dh.grid()).not.toContainText(t("dataHealth.list.fill"));
  await dh.act(visaName(), listed(2)).click();
  await element(dh.pane().getByRole("button", { name: NAMES[2] })).toBeVisible();
  await element(dh.pane().getByText(`${t("dataHealth.field.job")} · ${t("dataHealth.stat.undated")}`)).toBeVisible();
  await element(dh.save()).toHaveCount(0);
  await dh.pane().getByRole("button", { name: NAMES[2] }).click();
  await element(dh.save()).toBeVisible();
}, 60_000);

test("a contract about to end offers its renewal and never something to fill", async () => {
  await dh.open({ gaps: [{ step: "CONTRACT_END", field: "contract_ending", due_on: "2026-11-20", due_in_days: 10, window: "LATER", who: [1] }] });
  const renew = t("dataHealth.pane.renew");
  await element(dh.grid().getByRole("link", { name: `${t("dataHealth.field.contract_ending")} ${renew}` })).toHaveAttribute("href", new RegExp(`${id(1)}.*CONTRACT_RENEWAL`));
  await dh.grid().getByRole("row", { name: new RegExp(NAMES[1]!) }).click();
  await element(dh.pane().getByRole("link", { name: renew })).toBeVisible();
  await element(dh.grid()).not.toContainText(t("dataHealth.list.fill"));
  await element(dh.pane()).not.toContainText(t("dataHealth.pane.first", { field: t("dataHealth.field.contract_ending") }));
}, 60_000);

test("several people missing one value are handed to the bulk edit with that one column", async () => {
  await dh.open();
  await dh.act(visaName(), listed(2)).click();
  await dh.pane().getByRole("button", { name: t("dataHealth.action.bulkEdit") }).click();
  const grid = dh.page.getByRole("grid");
  await element(grid).toContainText(NAMES[1]!);
  await element(grid).toContainText(NAMES[2]!);
  await element(grid.getByRole("columnheader", { name: new RegExp(t("bulkGrid.field.residence_status")) })).toBeVisible();
  await element(grid.getByRole("columnheader", { name: new RegExp(t("bulkGrid.field.address")) })).toHaveCount(0);
}, 60_000);

test.each([
  { width: 390, pane: false },
  { width: 1024, pane: true },
  { width: 1100, pane: true },
])("no two texts of a row lie on each other at $width px", async ({ width, pane }) => {
  await dh.page.setViewportSize({ width, height: 900 });
  await dh.open({ gaps: [VISA, WAGE, JOB] });
  if (pane) await dh.act(visaName(), listed(2)).click();
  await element(dh.grid()).toContainText(t("dataHealth.stepIn.PAYDAY", { month: fmtMonth("2026-11", "name") }));
  const overlaps = await dh.grid().evaluate((table) => [...table.querySelectorAll("tr")].flatMap((row) => {
    const cells = [...row.querySelectorAll("td")].filter((cell) => cell.textContent && cell.getClientRects().length)
      .map((cell) => ({ text: cell.textContent, box: cell.getBoundingClientRect() }));
    return cells.flatMap((a, i) => cells.slice(i + 1)
      .filter((b) => a.box.left < b.box.right - 1 && b.box.left < a.box.right - 1 && a.box.top < b.box.bottom - 1 && b.box.top < a.box.bottom - 1)
      .map((b) => `${a.text} / ${b.text}`));
  }));
  expect(overlaps).toEqual([]);
}, 60_000);

test("a detail a colleague recorded first is left as it is, and the screen says who and what was typed once the pane has gone on", async () => {
  await dh.open();
  await dh.act(visaName(), listed(2)).click();
  await dh.pane().getByRole("combobox", { name: visaName() }).selectOption("E-9");
  // The colleague's save lands between the opening and the press: the server judges by the record's version.
  await dh.page.route("**/api/v1/employees/*", (route) => {
    if (route.request().method() !== "PATCH") return route.fallback();
    dh.now.sent.push({ person: 0, changes: {} });
    dh.now.gaps = dh.now.gaps.map((gap) => ({ ...gap, who: gap.who.filter((n) => n !== 1) }));
    return route.fulfill({ status: 409, json: { error: { code: "conflict", message: "" } } });
  });
  await dh.page.route("**/api/v1/employees/*/corrections*", (route) =>
    route.fulfill({ json: { items: [{ field: "residence_status", actor_name: NAMES[3], recorded_at: "2026-11-10T00:00:01Z" }], next_cursor: null } }));
  await dh.save().click();
  await element(dh.person(2)).toBeVisible();
  const said = dh.page.getByRole("alert").filter({ hasText: t("empCard.quick.left", { field: visaName() }) });
  await element(said).toContainText(NAMES[3]!);
  await element(said).toContainText("E-9");
}, 60_000);

test("a change nobody can tell is said first, and the next press goes over it", async () => {
  await dh.open();
  await dh.act(visaName(), listed(2)).click();
  await dh.pane().getByRole("combobox", { name: visaName() }).selectOption("E-9");
  const versions: string[] = [];
  await dh.page.route("**/api/v1/employees/*", (route) => {
    if (route.request().method() !== "PATCH") return route.fallback();
    versions.push((route.request().postDataJSON() as { expected_updated_at: string }).expected_updated_at);
    if (versions.length > 1) return route.fallback();
    dh.now.sent.push({ person: 0, changes: {} });
    return route.fulfill({ status: 409, json: { error: { code: "conflict", message: "" } } });
  });
  await dh.page.route("**/api/v1/employees/*/corrections*", (route) => route.fulfill({ json: { items: [], next_cursor: null } }));
  const reads = () => dh.now.asked.filter((url) => url.pathname === `/api/v1/employees/${id(1)}`).length;
  const before = reads();
  await dh.save().click();
  await element(dh.page.getByRole("alert").filter({ hasText: t("empCard.quick.left", { field: visaName() }) })).toBeVisible();
  // Read once to judge the refusal and once more for the pane, which then holds the version the next press goes over.
  await expect.poll(reads).toBeGreaterThanOrEqual(before + 2);
  await dh.save().click();
  await element(dh.person(2)).toBeVisible();
  expect(versions).toEqual(["2026-11-10T00:00:00Z", "2026-11-10T00:00:01Z"]);
}, 60_000);

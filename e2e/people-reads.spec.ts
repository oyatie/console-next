import { readFileSync } from "node:fs";
import { ko } from "../packages/i18n/src/catalogs/ko";
import { expect, test } from "@playwright/test";
import ExcelJS from "exceljs";
import { expectAccessible } from "./a11y";
import { go, kstDate, registerEmployee, reloadAndWait } from "./flows";
import { STAFFED, staffedTenant } from "./setup-flows";
import { chooseWorkbook, confirmImportColumns } from "./helpers/import";
import { expectStat, filterRail, openPaneRecord, orgRail, rosterFind } from "./helpers/roster";

// The directory reads (PEOPLE-B): the roster's employment-type column and chip counts from the facets read, a
// download that asks its purpose first and holds no personal identifiers, and the exit list's name search.
test("roster facets, employment type, purposeful download and exit search", { tag: "@hr" }, async ({ browser }) => {
  const { admin } = await staffedTenant(browser, "reads", "명부상사");
  await registerEmployee(admin, { name: "고정규", number: "RD-0001", position: "사원" });
  await registerEmployee(admin, { name: "나계약", number: "RD-0002", position: "사원", unit: STAFFED.team, contractEnd: kstDate(30) });

  await go(admin, "/people");
  await expectStat(admin, ko["roster.view.current"], "2");
  await expect(admin.getByRole("row", { name: /고정규/ })).toContainText("정규직");
  await expect(admin.getByRole("row", { name: /나계약/ })).toContainText("계약직");
  // The ending-contract view returns the one person inside its displayed window.
  const ending = filterRail(admin).getByRole("checkbox", { name: ko["people.rail.contractEnding"], exact: true });
  // The rail draws the count in the checkbox's label, outside its accessible name.
  await expect(ending.locator("..").locator("data")).toHaveText("1");
  await ending.click();
  const filtered = admin.getByRole("grid");
  await expect(filtered.locator("[data-row-id]")).toHaveCount(1);
  await expect(filtered.getByRole("rowheader", { name: "나계약", exact: true })).toBeVisible();
  await ending.click();
  await expect(filtered.locator("[data-row-id]")).toHaveCount(2);
  await expectAccessible(admin, "roster with the employment column");

  // A typed team name offers the team with everybody under it; pressing it shows exactly those people.
  const people = filtered.locator("[data-row-id]"), letters = admin.getByRole("group", { name: ko["people.index.label"], exact: true });
  const headcount = (count: number) => ko["common.headcount"].replace("{count, number}", String(count));
  const letGo = (name: string) => ko["people.narrowed.remove"].replace("{name}", name);
  await expect(letters).toBeVisible();
  await rosterFind(admin).fill(STAFFED.division);
  await expect(letters).toHaveCount(0);
  await admin.getByRole("button", { name: `${STAFFED.division} ${headcount(2)}` }).click();
  await expect(rosterFind(admin)).toHaveValue("");
  await expect(people).toHaveCount(2);
  await rosterFind(admin).fill(STAFFED.team.slice(0, 2));
  await admin.getByRole("button", { name: `${STAFFED.team} ${headcount(1)}` }).click();
  await expect(people).toHaveCount(1);
  await expectStat(admin, ko["roster.view.current"], "1");
  // The tree opens down to the chosen team, and the chip beside the search lets it go.
  await expect(orgRail(admin).getByRole("checkbox", { name: STAFFED.team, exact: true })).toBeChecked();
  await expectAccessible(admin, "roster narrowed to a team");
  await reloadAndWait(admin);
  await expect(people).toHaveCount(1);
  await admin.getByRole("button", { name: letGo(STAFFED.team), exact: true }).click();
  await expect(people).toHaveCount(2);

  // The hire date is narrowed on its own header.
  await filtered.getByRole("button", { name: ko["people.hired.filter"], exact: true }).click();
  const dates = admin.getByRole("dialog", { name: ko["people.col.hired"], exact: true });
  await dates.getByRole("textbox", { name: ko["people.hired.from"] }).fill(kstDate(1));
  await dates.getByRole("textbox", { name: ko["people.hired.from"] }).press("Enter");
  await expect(people).toHaveCount(0);
  await admin.keyboard.press("Escape");
  await admin.getByRole("button", { name: letGo(ko["people.hired.since"].replace("{from}", kstDate(1))), exact: true }).click();
  await expect(people).toHaveCount(2);

  // The download asks why first, says it is logged, and carries no resident number or pay.
  const exportButton = admin.getByRole("button", { name: ko["roster.export"] });
  const dialog = admin.getByRole("dialog", { name: ko["roster.export.title"] });
  await exportButton.focus();
  await exportButton.press("Enter");
  await expect(dialog).toBeVisible();
  await admin.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(exportButton).toBeFocused();
  await exportButton.click();
  await expect(dialog.getByRole("radio", { name: ko["roster.export.directory"], exact: true })).toBeChecked();
  await expect(dialog).toContainText("접속기록에 남습니다");
  await dialog.getByRole("button", { name: "2명 내려받기" }).click();
  await expect(dialog.getByRole("link", { name: `${ko["roster.export.purpose"]}: ${ko["uiField.valueMissing"]}`, exact: true })).toBeVisible();
  const purpose = dialog.getByRole("combobox", { name: ko["roster.export.purpose"] });
  await purpose.selectOption("INTERNAL_REVIEW");
  await expectAccessible(admin, "roster download dialog");
  const download = admin.waitForEvent("download");
  await dialog.getByRole("button", { name: "2명 내려받기" }).click();
  const file = await download;
  expect(file.suggestedFilename()).toBe(`직원명부-${kstDate()}.xlsx`);
  // The sheet is the list on screen: its columns, a number kept as text and a date as a date.
  const book = new ExcelJS.Workbook();
  await book.xlsx.readFile(await file.path());
  const list = book.worksheets[0]!;
  const heads = (list.getRow(1).values as string[]).slice(1);
  const screen = ["company", "workplace", "org_unit", "position"] as const;
  expect(heads.slice(0, 6)).toEqual([ko["people.col.name"], ko["import.target.employee_number"], ...screen.map((c) => ko[`import.target.${c}`])]);
  // Neither a resident number, an account or pay, nor the personal columns nobody chose.
  for (const key of ["rrn", "phone", "address", "birth_date"] as const) expect(heads).not.toContain(ko[`import.target.${key}`]);
  const column = (heading: string) => list.getColumn(heads.indexOf(heading) + 1).values.slice(2);
  expect(column(ko["people.col.name"])).toHaveLength(2);
  expect(column(ko["import.target.employee_number"])).toEqual(["RD-0001", "RD-0002"]);
  expect(column(ko["import.target.employment_type"])).toEqual([ko["enum.employmentType.REGULAR"], ko["enum.employmentType.CONTRACT"]]);
  expect(column(ko["import.target.employment_status"])).toEqual([ko["enum.employeeStatus.ACTIVE"], ko["enum.employeeStatus.ACTIVE"]]);
  expect(column(ko["import.target.hire_date"]).every((v) => v instanceof Date)).toBe(true);
  // What an import used to leave blank: the legal entity and the workplace in force.
  for (const key of ["company", "workplace"] as const) expect(column(ko[`import.target.${key}`]).every(Boolean)).toBe(true);
  await expect(dialog).toBeHidden();
  // The next download starts from the last purpose and takes the ticked person alone; a phone number in it takes the passkey.
  await filtered.getByRole("row", { name: /RD-0002/ }).locator("label", { has: admin.getByRole("checkbox") }).click();
  const takeOne = ko["roster.export.ticked"].replace("{count, number}", "1");
  await admin.locator("[data-selection-bar]").getByRole("button", { name: ko["roster.export"], exact: true }).click();
  await expect(purpose).toHaveValue("INTERNAL_REVIEW");
  await dialog.getByText(ko["roster.columns.title"], { exact: true }).click();
  await dialog.getByText(ko["import.target.phone"], { exact: true }).click();
  const asked = admin.waitForRequest((request) => request.url().includes("/employees/export.csv"));
  const second = admin.waitForEvent("download");
  await dialog.getByRole("button", { name: takeOne, exact: true }).click();
  expect((await asked).headers()["x-passkey-assertion"]).toContain("PII_REVEAL");
  const picked = new ExcelJS.Workbook();
  await picked.xlsx.readFile(await (await second).path());
  expect(picked.worksheets[0]!.getColumn(2).values.slice(2)).toEqual(["RD-0002"]);
  await expect(dialog).toBeHidden();

  // Taken back in, the file asks nothing and changes nobody.
  await go(admin, "/people/import");
  await chooseWorkbook(admin, file.suggestedFilename(), readFileSync(await file.path()));
  await admin.getByRole("button", { name: ko["import.preview"] }).click();
  await confirmImportColumns(admin);
  await admin.getByRole("button", { name: ko["import.dryRun"] }).click();
  await expect(admin.getByRole("button", { name: ko["import.apply"].replace(/\{\w+, number\}/g, "0") })).toBeVisible();

  // An exit case is found by the person's name or number, and the chips count the search.
  await go(admin, "/people");
  await admin.getByRole("rowheader", { name: "나계약", exact: true }).click();
  await openPaneRecord(admin);
  await admin.getByRole("button", { name: "퇴직 보고" }).click();
  const sheet = admin.getByRole("dialog");
  await expect(sheet).toContainText("RD-0002");
  await sheet.getByRole("textbox", { name: /^마지막 근무일/ }).fill(kstDate(7));
  await sheet.getByLabel("퇴직 경위").fill("계약 종료 전 이직");
  await sheet.getByRole("button", { name: "퇴직 보고 1명 적용" }).click();
  await expect(sheet).toBeHidden();
  await expect(admin.getByRole("region", { name: "퇴직" }).last()).toContainText("보고됨");
  await go(admin, "/people/exits");
  const find = admin.getByRole("searchbox", { name: "이름 또는 사번" });
  await find.fill("RD-0001");
  await find.press("Enter");
  await expect(admin.getByText("조건에 맞는 퇴직 건이 없습니다")).toBeVisible();
  await find.fill("나계약");
  await find.press("Enter");
  await expect(admin.getByRole("rowheader", { name: /나계약/ })).toBeVisible();
  await expectAccessible(admin, "exit list searched by name");
});

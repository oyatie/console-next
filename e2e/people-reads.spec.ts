import { ko } from "../packages/i18n/src/catalogs/ko";
import { expect, test } from "@playwright/test";
import { expectAccessible } from "./a11y";
import { go, kstDate, registerEmployee } from "./flows";
import { STAFFED, staffedTenant } from "./setup-flows";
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
  await admin.reload();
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
  await dialog.getByText(ko["roster.export.directory"], { exact: true }).click();
  await expect(dialog).toContainText("접속기록에 남습니다");
  await dialog.getByRole("button", { name: "2명 내려받기" }).click();
  await expect(dialog).toContainText("용도를 선택하십시오");
  await dialog.getByText("내부 검토", { exact: true }).click();
  await expectAccessible(admin, "roster download dialog");
  const download = admin.waitForEvent("download");
  await dialog.getByRole("button", { name: "2명 내려받기" }).click();
  const file = await download;
  expect(file.suggestedFilename()).toBe(`직원명부-${kstDate()}.csv`);
  const parts = await (await file.createReadStream()).toArray();
  const csv = Buffer.concat(parts).toString("utf8");
  expect(csv).toContain("RD-0001");
  expect(csv).toContain("RD-0002");
  expect(csv.split("\n")[0]).not.toMatch(/rrn|resident|pay|account/i);
  await expect(dialog).toBeHidden();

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

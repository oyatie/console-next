// SPDX-License-Identifier: LicenseRef-Proprietary
import { loadCatalog, t } from "@console/i18n";
import { expect, type Locator, type Page } from "@playwright/test";

/** The screen's section links (insurance filings, the worker register), the current one aria-current. Needs the ko catalog. */
export const statutorySections = (page: Page) => page.getByRole("main").getByRole("navigation", { name: t("statutory.title"), exact: true });
export const statutorySection = (page: Page, view: "insurance" | "register") =>
  statutorySections(page).getByRole("link", { name: t(`statutory.${view}`), exact: true });

export async function filingRow(page: Page, insurer: string, kind: string, employee: string) {
  await loadCatalog("ko");
  const search = page.getByRole("searchbox", { name: t("statutory.search"), exact: true });
  if (await search.inputValue() !== employee) {
    const filtered = page.waitForResponse(response => {
      const url = new URL(response.url());
      return response.request().method() === "GET" && url.pathname.endsWith("/statutory/insurance-filings") && url.searchParams.get("search") === employee;
    });
    await search.fill(employee);
    await search.press("Enter");
    await filtered;
  }
  const grid = page.getByRole("grid", { name: t("statutory.insurance"), exact: true });
  // A wide list draws the filing in its own cell; beside the open pane a card joins it with the 사번 and the 사업장.
  const row = grid.getByRole("row").filter({ hasText: `${insurer} · ${kind}` });
  await row.scrollIntoViewIfNeeded();
  await expect(row).toBeInViewport();
  return row;
}

/** The 해야 함 view: its name carries the count of filings still to do. Needs the ko catalog. */
export const pendingView = (page: Page) =>
  page.getByRole("group", { name: t("statutory.action"), exact: true }).getByRole("button", { name: new RegExp(`^${t("statutory.pending")}`) });

/**
 * A filing still to do in the wide list: listed under the pressed 해야 함 view, its 완료 증빙 reading 해야 함, or 법령 검토
 * 대기 while the law's deadline is held, and never a completion.
 */
export async function expectToDo(row: Locator) {
  await loadCatalog("ko");
  await expect(pendingView(row.page())).toHaveAttribute("aria-pressed", "true");
  await expect(row).toContainText(new RegExp(`${t("statutory.pending")}|${t("statutory.codeHold")}`));
}

/**
 * A filing still to do, read beside its open pane: listed under the pressed 해야 함 view, its pane offering 처리 기록
 * and no 되돌리기. A card beside the open pane draws no state of its own.
 */
export async function expectToDoInPane(row: Locator) {
  await loadCatalog("ko");
  const page = row.page();
  await expect(pendingView(page)).toHaveAttribute("aria-pressed", "true");
  await expect(row).toBeVisible();
  const pane = filingPane(page);
  await expect(pane.getByRole("button", { name: t("statutory.record"), exact: true })).toBeVisible();
  await expect(pane.getByRole("button", { name: t("statutory.undo"), exact: true })).toHaveCount(0);
}

/** The filing pane (신고 상세): a row's dates, facts and its commands. Needs the ko catalog. */
export const filingPane = (page: Page) => page.getByRole("complementary", { name: t("statutory.detailTitle"), exact: true });

/** Opens `row`'s filing in the pane with the row's own 열기 and returns the pane. */
export async function openFiling(row: Locator) {
  await loadCatalog("ko");
  await row.getByRole("button", { name: new RegExp(`${t("statutory.openCol")}$`) }).click();
  const pane = filingPane(row.page());
  await expect(pane).toBeVisible();
  return pane;
}

/** Opens `row`'s filing and presses `command` in the pane (처리 기록, 되돌리기, 신고 요청·근로월 기록); returns the pane. */
export async function filingCommand(row: Locator, command: string) {
  const pane = await openFiling(row);
  await pane.getByRole("button", { name: command, exact: true }).click();
  return pane;
}

export async function selectFilingFact(page: Page, dialog: Locator, label: string, option: string) {
  const control = dialog.getByRole("button", { name: new RegExp(`(?:^|\\s)${label}(?:\\s|$)`) });
  await control.click();
  await page.getByRole("option", { name: option, exact: true }).click();
}

export async function prepareFilingCompletion(page: Page, dialog: Locator) {
  await selectFilingFact(page, dialog, "처리 방법", "신고 완료");
  for (const [label,value] of [["생년월일","1990-01-01"],["월 소정근로시간","160"],["주 소정근로시간","40"],["계속 근로 개월 수","3"]] as const) {
    const input = dialog.getByLabel(new RegExp(`^${label}`));
    if (await input.count()) await input.fill(value);
  }
  for (const label of ["일용근로자", "근로자성이 없는 임원", "외국인"]) {
    if (await dialog.getByRole("button", { name: new RegExp(`(?:^|\\s)${label}(?:\\s|$)`) }).count()) await selectFilingFact(page, dialog, label, "미해당");
  }
}

export async function resolveFilingNotApplicable(page: Page, row: Locator) {
  await loadCatalog("ko");
  const direct = row.getByRole("button", { name: t("statutory.record"), exact: true });
  // A pane left open shows the filing last opened, not necessarily this row's: open this row's own.
  if (await direct.count()) await direct.click();
  else await filingCommand(row, t("statutory.record"));
  const dialog=page.getByRole("dialog");
  await selectFilingFact(page,dialog,"처리 방법","미해당");
  await selectFilingFact(page,dialog,"미해당 사유","그 밖의 법정 미해당 사유");
  await dialog.getByRole("textbox",{name:/^사유의 근거/}).fill("공단 확인 · 별도 법정 적용 제외 근거 보관");
  await dialog.getByRole("button",{name:"미리보기",exact:true}).click();
  await expect(dialog).toContainText("신고일은 기록하지 않으며");
  await dialog.getByRole("button",{name:"미해당",exact:true}).click();
  await expect(dialog).toBeHidden();
}

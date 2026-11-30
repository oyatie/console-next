// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type Locator, type Page } from "@playwright/test";
import { ko } from "../../packages/i18n/src/catalogs/ko";
import type { ScreenMessageId } from "../../packages/i18n/src/catalogs/en";

// The Console roster (/people): the 인원 현황 strip, the search, the 소속 rail and the 직원 상세 pane.

/** One status in the 인원 현황 strip: the button that filters by it (its dt) and the count drawn in the dd beside it. */
export function rosterStat(page: Page, label: string) {
  const term = page.getByLabel(ko["people.stat.label"], { exact: true }).getByRole("term").filter({ has: page.getByRole("button", { name: label, exact: true }) });
  return { button: term.getByRole("button"), count: term.locator("xpath=following-sibling::dd[1]") };
}

/** The status's count in the strip is exactly `count`. */
export const expectStat = (page: Page, label: string, count: string) => expect(rosterStat(page, label).count).toHaveText(count);

/** The roster's search, by name or 사번. */
export const rosterFind = (page: Page) => page.getByRole("searchbox", { name: ko["roster.find"], exact: true });

/** The roster's filter rail (소속, 고용 형태, 누락 정보, 예정 and its reset), named in `words` (the page's language). */
export const filterRail = (page: Page, words: Record<ScreenMessageId, string> = ko) => page.getByRole("navigation", { name: words["people.filter.label"], exact: true });

/** The rail's 소속 facet: 법인 and their 사업장, each with its count. */
export const orgRail = (page: Page, words: Record<ScreenMessageId, string> = ko) => filterRail(page, words).getByRole("region", { name: words["people.rail.org"], exact: true });

/** The 직원 상세 pane a roster row opens. */
export const recordPane = (page: Page) => page.getByRole("complementary", { name: ko["people.panel"], exact: true });

/** Opens the pane's person on their 인사카드 (탭으로 열기); `click` lets a click budget count the press. */
export async function openPaneRecord(page: Page, click = (l: Locator) => l.click()) {
  await click(recordPane(page).getByRole("button", { name: ko["uiFlexibleColumns.openInTab"], exact: true }));
  await expect(page).toHaveURL(/\/people\/[\w-]+$/);
}

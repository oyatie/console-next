// SPDX-License-Identifier: LicenseRef-Proprietary
import type { Page } from "@playwright/test";
import { t } from "@console/i18n";
import { ko } from "../../packages/i18n/src/catalogs/ko";

/**
 * Home's and the inbox's worklist: main, headed 할 일, holds its segments, notices, setup checklist and the table of
 * the same name. The work is that table's rows; the bands below it list some of the same work in tables of their own.
 */
export function worklist(page: Page) {
  const name = { name: ko["home.inbox.title"], exact: true };
  const main = page.getByRole("main").filter({ has: page.getByRole("heading", { level: 1, ...name }) });
  // A grid while its rows can be selected; a plain table during setup.
  const table = main.getByRole("grid", name).or(main.getByRole("table", name));
  return { main, rows: table.locator("[data-id]") };
}

/** The row for one task (its catalog text) on `title`: the row's selection box is where it names both. */
export function worklistRow(page: Page, task: string, title: string) {
  const select = page.getByRole("checkbox", { name: t("home.worklist.selectRow", { title: `${task} ${title}` }), exact: true });
  return worklist(page).rows.filter({ has: select });
}

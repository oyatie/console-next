import { expect, type Page } from "@playwright/test";
import { go } from "../flows";
import { rosterFind } from "../helpers/roster";
import { reloadWithoutStream, restoreStream } from "../helpers/stream";
import { HERO } from "./universe";

// Steps the employee-record specs share: opening a person, the record's own sheets, the grade list.

export const cardHeading = (page: Page, name = HERO.name) => page.getByRole("heading", { name, level: 1 });

/** Opens a person's 인사카드 from the roster by an exact 사번 (Enter on an exact number opens that person). */
export async function openByNumber(page: Page, no: string, name: string, status?: "EXITED") {
  await go(page, status ? `/people?status=${status}` : "/people");
  const find = rosterFind(page);
  await find.fill(no);
  await find.press("Enter");
  await expect(cardHeading(page, name)).toBeVisible();
}

/** The open side sheet (one at a time). */
export const sheet = (page: Page) => page.getByRole("dialog");

/** A pick from a chip group (React Aria radios: the label takes the press). */
export const pick = (scope: Page | ReturnType<Page["getByRole"]>, group: RegExp | string, name: string) =>
  scope.getByRole("radiogroup", { name: group }).getByText(name, { exact: true });

/** Fills the 성명 correction sheet of the open card; its commit is returned, not yet pressed. */
export async function correctName(page: Page, name: string) {
  await page.getByRole("button", { name: "성명 수정", exact: true }).click();
  await sheet(page).getByRole("textbox", { name: "성명", exact: true }).fill(name);
  await pick(sheet(page), /왜 정정합니까/, "입력 실수").click();
  return sheet(page).getByRole("button", { name: "인사 정보 1명 정정", exact: true });
}

/** Waits for a 바로 수정 receipt (saved, with its undo). */
export const savedToast = (page: Page) => expect(page.getByRole("status").filter({ hasText: "저장했습니다" })).toBeVisible();

/** A stale-write race the live stream cannot refresh away; settle the injected outage before measuring the edit. */
export async function cutRecordUpdates(page: Page) {
  await reloadWithoutStream(page);
  await page.evaluate(() => document.fonts.ready.then(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(r, 400))))));
  await page.evaluate(() => void window.__shifts?.splice(0));
}

export async function restoreRecordUpdates(page: Page) {
  await restoreStream(page, 60_000);
}

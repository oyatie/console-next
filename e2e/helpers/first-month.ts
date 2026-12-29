// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type Page } from "@playwright/test";
import { t } from "@console/i18n";
import { bootKo } from "../../packages/i18n/src/catalogs/boot";
import { chooseRadio, gotoAndWait, kstDate } from "../flows";
import { expectDrafts } from "./attendance-records";

const today = kstDate();
export const lastMonth = new Date(Date.UTC(Number(today.slice(0, 4)), Number(today.slice(5, 7)) - 2, 1)).toISOString().slice(0, 7);
export const PEOPLE = [
  { number: "FM-01", name: "Ara Cook", unit: "Kitchen", position: "Cook", hired: "2025-03-03", birth: "1990-04-05" },
  { number: "FM-02", name: "Bora Baker", unit: "Kitchen", position: "Baker", hired: "2025-05-12", birth: "1992-08-17" },
  { number: "FM-03", name: "Chan Waiter", unit: "Hall", position: "Waiter", hired: "2024-09-02", birth: "1988-01-23" },
] as const;
export const [ARA, BORA, CHAN] = PEOPLE;

// Monthly pay and the two taxes as the customer's accountant gives them. Pension 4.75 % (5 % for months of 2027), health
// 3.595 %, care 13.14 % of health and employment 0.9 %: each cut to ten won, employment to the won.
const PENSION_2027 = lastMonth >= "2027-01";
export const PAY = [
  { name: ARA.name, gross: 3_000_000, tax: 74_350, local: 7_430, pension: PENSION_2027 ? 150_000 : 142_500, health: 107_850, care: 14_170, employment: 27_000, net: PENSION_2027 ? 2_619_200 : 2_626_700 },
  { name: BORA.name, gross: 2_500_000, tax: 35_600, local: 3_560, pension: PENSION_2027 ? 125_000 : 118_750, health: 89_870, care: 11_800, employment: 22_500, net: PENSION_2027 ? 2_211_670 : 2_217_920 },
  { name: CHAN.name, gross: 2_750_000, tax: 54_000, local: 5_400, pension: PENSION_2027 ? 137_500 : 130_620, health: 98_860, care: 12_990, employment: 24_750, net: PENSION_2027 ? 2_416_500 : 2_423_380 },
];

export const words = (text: string) => new RegExp(text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
/** Minutes as the screens write them. */
export const clock = (minutes: number) => `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, "0")}`;
export const won = (amount: number) => amount.toLocaleString("ko-KR");

/** The page itself says that this account may not open it. */
export async function refusedPage(page: Page, path: string) {
  await gotoAndWait(page, path);
  await expect(page.getByRole("region", { name: bootKo["common.denied.title.plain"], exact: true })).toBeVisible();
}

/** Saves the month table's drafts with a paper sheet as their source. */
export async function saveDrafts(admin: Page, count: number) {
  await admin.getByRole("grid", { name: t("attendanceRecords.grid.label"), exact: true }).focus();
  await admin.keyboard.press("ControlOrMeta+s");
  const save = admin.getByRole("complementary", { name: words(t("attendanceRecords.save.title", { count })) });
  await chooseRadio(save, words(t("attendanceRecords.evidence.PAPER_SHEET")));
  const saved = admin.waitForResponse((r) => r.request().method() === "POST" && new URL(r.url()).pathname === "/api/v1/attendance/entries");
  await save.getByRole("button", { name: t("attendanceRecords.save.commit", { count }), exact: true }).click();
  expect((await saved).status()).toBe(201);
  await expectDrafts(admin, 0);
}

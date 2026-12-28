// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, beforeEach, expect as assert, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtMinutes } from "@console/i18n/format";
import { expect, type Locator } from "@playwright/test";
import entryWords from "../../../../../../backend/crates/attendance/domain/data/entry-words.json";
import { openBrowserTestPage, startHarness, type Page } from "../../../lib/browser-test";

let harness: Awaited<ReturnType<typeof startHarness>>;
let page: Page;
let sent: { kind: string; days?: unknown[]; slots?: { code: string; day: { kind: string; shift?: unknown } }[] }[] = [];
beforeAll(async () => {
  await loadCatalog("ko");
  harness = await startHarness("attendance-pattern-sheet", `
    import { createElement as h } from 'react';
    import { createRoot } from 'react-dom/client';
    import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
    import { loadCatalog } from '@console/i18n';
    import { PatternSheet } from '/apps/web/src/features/attendance/ui/pattern-sheet.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('ko');
    window.presses = 0;
    addEventListener('pointerdown', () => window.presses++, true);
    createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() }, h(PatternSheet, { open: true, onClose() {}, onAdded() { document.title = 'added'; } })));
  `);
  page = harness.page;
  await page.route("**/api/v1/attendance/patterns", async (route) => {
    sent.push(route.request().postDataJSON());
    await route.fulfill({ status: 201, json: { id: "019a0000-0000-7000-8000-000000000001", name: "Pattern" } });
  });
}, 60_000);
afterAll(async () => { await harness?.close(); });
beforeEach(async () => {
  sent = [];
  await page.setViewportSize({ width: 1440, height: 900 });
  await openBrowserTestPage(page, harness.url, page.getByRole("dialog"));
});

const box = (scope: Locator, label: string) => scope.getByRole("textbox", { name: new RegExp(`^${label}`) });
const button = (scope: Locator | Page, name: string) => scope.getByRole("button", { name, exact: true });
const weekday = (i: 0 | 1 | 2 | 3 | 4 | 5 | 6) => page.getByRole("group", { name: t(`attendancePatterns.weekday.${i}`), exact: true });
const slot = (n: number) => page.getByRole("group", { name: t("attendancePatterns.slots.nth", { n }), exact: true });
const pick = (scope: Locator | Page, text: string) => scope.getByText(text, { exact: true }).click();
const kindOf = (scope: Locator, kind: "WORK" | "REST_DAY" | "WEEKLY_HOLIDAY") => pick(scope, t(`attendance.dayKind.${kind}`));
const start = () => t("attendancePatterns.day.start");
const end = () => t("attendancePatterns.day.end");
const from = (n: number) => t("attendancePatterns.day.breakStart", { n });
const undo = () => t("attendancePatterns.day.copyUndo");
const to = (n: number) => t("attendancePatterns.day.breakEnd", { n });
const commit = () => button(page, t("attendancePatterns.pattern.commit", { name: "Pattern" }));
/** Name, kind and holiday rule: two presses, the name typed. */
async function begin(kind: "WEEKLY" | "ROTATION") {
  await box(page.getByRole("dialog"), t("attendancePatterns.pattern.name")).fill("Pattern");
  await pick(page, t(`attendancePatterns.kind.${kind}`));
  await pick(page, t(`attendancePatterns.holidayRule.${kind === "WEEKLY" ? "OFF" : "WORK"}`));
}
/** Text pasted where the keyboard is, as the clipboard holds it: a text field drops the ends of its lines by itself. */
const paste = (field: Locator, text: string) => field.evaluate((el, copied) => {
  const event = new Event("paste", { bubbles: true, cancelable: true });
  Object.defineProperty(event, "clipboardData", { value: { getData: () => copied } });
  if (el.dispatchEvent(event)) document.execCommand("insertText", false, copied.replace(/\r?\n/g, " "));
}, text);
const presses = () => page.evaluate(() => (window as unknown as { presses: number }).presses);

test("a week of five days with two breaks: one day typed the short way, one press for the other four", async () => {
  await begin("WEEKLY");
  const monday = weekday(0);
  await box(monday, start()).focus();
  await page.keyboard.type("9-18");
  // The day's scheduled time follows each key, before the field is left.
  await expect(monday).toContainText(t("attendancePatterns.day.scheduled", { time: fmtMinutes(540) }));
  await box(monday, from(1)).focus();
  await expect(box(monday, start())).toHaveValue("09:00");
  await expect(box(monday, end())).toHaveValue("18:00");
  await page.keyboard.type("12-13, 15:00-15:15");
  await expect(monday).toContainText(t("attendancePatterns.day.scheduled", { time: fmtMinutes(465) }));
  await expect(box(monday, from(2))).toBeFocused();
  await button(monday, t("attendancePatterns.day.copy")).click();
  await expect(box(monday, from(1))).toHaveValue("12:00");
  await expect(box(monday, from(2))).toHaveValue("15:00");
  await expect(box(monday, to(2))).toHaveValue("15:15");
  await expect(box(weekday(4), to(2))).toHaveValue("15:15");
  assert(await presses()).toBe(3);
  // A different Friday was written over: the way back stands beside the press until something else is entered.
  await button(monday, undo()).click();
  await expect(box(weekday(4), start())).toHaveValue("");
  await expect(box(monday, to(2))).toHaveValue("15:15");
  await button(monday, t("attendancePatterns.day.copy")).click();
  await box(weekday(4), end()).focus();
  await page.keyboard.press("Tab");
  await expect(button(monday, undo())).toBeVisible();
  await box(weekday(4), end()).fill("17");
  await expect(button(monday, undo())).toHaveCount(0);
  await box(weekday(4), end()).fill("18");
  await commit().click();
  await expect.poll(() => sent.length).toBe(1);
  const work = { kind: "WORK", shift: { start: 540, end: 1080, breaks: [{ start: 720, end: 780 }, { start: 900, end: 915 }] } };
  assert(sent[0]!.days).toEqual([work, work, work, work, work, { kind: "REST_DAY" }, { kind: "WEEKLY_HOLIDAY" }]);
}, 60_000);

test("times typed with a word for morning or afternoon are read to their last digit", async () => {
  const [am, pm] = [entryWords.words.am[0]!, entryWords.words.pm[0]!];
  await begin("WEEKLY");
  const monday = weekday(0);
  await box(monday, start()).focus();
  await page.keyboard.type(`${pm} 1:30`);
  await box(monday, end()).focus();
  await page.keyboard.type(`${pm} 10:30`);
  await box(monday, from(1)).focus();
  await page.keyboard.type([`${pm} 03:00 - ${pm} 03:10`, `${pm} 04:30 - ${pm} 04:45`, `${pm} 06:00 - ${pm} 07:00`, `${pm} 08:50 - ${pm} 09:05`].join(", "));
  await page.keyboard.press("Tab");
  await expect(box(monday, start())).toHaveValue("13:30");
  await expect(box(monday, end())).toHaveValue("22:30");
  await expect(box(monday, to(4))).toHaveValue("21:05");
  await box(weekday(1), end()).fill(`${am} 12:05`);
  await box(weekday(1), start()).focus();
  await expect(box(weekday(1), end())).toHaveValue("00:05");
}, 60_000);

test("a day is named once, only what must be entered is marked, and more breaks than a day takes say so", async () => {
  await begin("WEEKLY");
  const monday = weekday(0);
  const [required, optional] = [t("uiField.required"), t("uiField.optional")];
  const text = (await monday.innerText()).replace(/\s+/g, " ");
  assert(text.startsWith(`${t("attendancePatterns.day.kind", { day: t("attendancePatterns.weekday.0") })} ${required} `)).toBe(true);
  assert([text.split(required).length - 1, text.includes(optional)]).toEqual([3, false]);
  const tooMany = monday.getByText(t("attendancePatterns.day.tooManyBreaks", { max: 4 }));
  await box(monday, from(1)).fill("10-10:10, 11-11:10, 12-13, 15-15:10, 16-16:10");
  await expect(tooMany).toHaveCount(0);
  await page.keyboard.press("Tab");
  await expect(tooMany).toBeVisible();
  await expect(box(monday, from(1))).toHaveValue("10-10:10, 11-11:10, 12-13, 15-15:10, 16-16:10");
  await expect(monday.getByText(t("attendancePatterns.day.badClock"))).toHaveCount(0);
  await box(monday, from(1)).fill("10-10:10, 12-13, 13-13:15, 15-15:10");
  await box(monday, start()).fill("9-18");
  // Two breaks that touch are one, of an hour and a quarter.
  await expect(monday).toContainText(t("attendancePatterns.day.scheduled", { time: fmtMinutes(540 - 95) }));
  await expect(button(monday, t("attendancePatterns.day.breakAdd"))).toHaveAccessibleDescription(new RegExp(`^${t("attendancePatterns.day.tooManyBreaks", { max: 4 })}`));
  // A fifth typed in the last line, left by a press on another day's kind, which is taken.
  await box(monday, from(4)).fill("15-15:10, 16-16:10");
  await kindOf(weekday(1), "REST_DAY");
  await expect(weekday(1).getByRole("radio", { checked: true })).toHaveValue("REST_DAY");
  await expect(box(monday, from(4))).toHaveAccessibleDescription(t("attendancePatterns.day.tooManyBreaks", { max: 4 }));
  await expect(box(monday, from(4))).toHaveValue("15-15:10, 16-16:10");
}, 60_000);

test("a press made while a field still holds a wrong time lands on what was pressed", async () => {
  await begin("WEEKLY");
  const monday = weekday(0);
  await box(monday, from(1)).focus();
  await page.keyboard.type("12-13:x");
  await button(monday, t("attendancePatterns.day.breakAdd")).click();
  await expect(box(monday, from(2))).toBeFocused();
  await expect(monday.getByText(t("attendancePatterns.day.badClock"))).toHaveCount(1);
}, 60_000);

test("a break is added with a press, takes the keyboard, and is removed again", async () => {
  await begin("WEEKLY");
  const monday = weekday(0);
  const add = button(monday, t("attendancePatterns.day.breakAdd"));
  await expect(button(monday, t("attendancePatterns.day.breakRemove", { n: 1 }))).toHaveCount(0);
  // A line added and removed leaves nothing behind: a list typed next keeps the keyboard in its own field.
  await add.click();
  await button(monday, t("attendancePatterns.day.breakRemove", { n: 2 })).click();
  await box(monday, from(1)).focus();
  await page.keyboard.type("12-13,15-16");
  await expect(box(monday, from(2))).toBeFocused();
  await expect(box(monday, from(2))).toHaveValue("15-16");
  await button(monday, t("attendancePatterns.day.breakRemove", { n: 2 })).click();
  await add.click();
  await expect(box(monday, from(2))).toBeFocused();
  await page.keyboard.type("15");
  await box(monday, to(2)).fill("15:x");
  // A time is called unreadable once the field is left, not at each key.
  await expect(monday.getByText(t("attendancePatterns.day.badClock"))).toHaveCount(0);
  await box(monday, end()).focus();
  await expect(monday.getByText(t("attendancePatterns.day.badClock"))).toHaveCount(1);
  await expect(box(monday, from(2))).toHaveValue("15:00");
  await button(monday, t("attendancePatterns.day.breakRemove", { n: 1 })).click();
  await expect(box(monday, from(1))).toHaveValue("15:00");
  await expect(add).toBeFocused();
  for (const n of [2, 3, 4]) {
    await add.click();
    await expect(box(monday, from(n))).toBeFocused();
  }
  await expect(add).toHaveAttribute("aria-disabled", "true");
}, 60_000);

test("a 14-day two-shift cycle: the codes in one line, each shift once, then one press for its code", async () => {
  await begin("ROTATION");
  const code = box(slot(1), t("attendancePatterns.slots.code", { n: 1 }));
  const tooLong = slot(1).getByText(t("attendancePatterns.slots.tooLong", { max: 4 }));
  // A name too long for a code stays as typed and says so once the field is left.
  await code.focus();
  await page.keyboard.type("Morning");
  await expect(tooLong).toHaveCount(0);
  await page.keyboard.press("Tab");
  await expect(tooLong).toBeVisible();
  await expect(code).toHaveValue("Morning");
  await code.fill("");
  await page.keyboard.type("DDDDDOONNNNNOO");
  await page.keyboard.press("Tab");
  await expect(page.getByText(t("attendancePatterns.slots.cycle", { days: 14 }), { exact: true })).toBeVisible();
  const copy = (n: number) => button(slot(n), t("attendancePatterns.slots.copy")).click();
  const shift = async (n: number, hours: string, rest: string) => {
    await kindOf(slot(n), "WORK");
    await box(slot(n), start()).focus();
    await page.keyboard.type(hours);
    await box(slot(n), from(1)).focus();
    await page.keyboard.type(rest);
    await copy(n);
  };
  await shift(1, "8-17", "12-13");
  await shift(8, "20-5", "0-1");
  await kindOf(slot(6), "REST_DAY");
  await copy(6);
  await kindOf(slot(7), "WEEKLY_HOLIDAY");
  await kindOf(slot(14), "WEEKLY_HOLIDAY");
  // A press far down a long sheet scrolls what is in it, never the sheet itself out of the window.
  assert((await page.getByRole("dialog").boundingBox())!.y).toBe(0);
  // A slot whose times are not entered yet has nothing to give to the finished ones of its code.
  await box(slot(2), t("attendancePatterns.day.start")).fill("");
  await expect(button(slot(2), t("attendancePatterns.slots.copy"))).toHaveCount(0);
  await box(slot(2), t("attendancePatterns.day.start")).fill("8");
  await commit().click();
  await expect.poll(() => sent.length).toBe(1);
  assert(await presses()).toBe(11);
  const slots = sent[0]!.slots!;
  assert(slots.map((x) => x.code).join("")).toBe("DDDDDOONNNNNOO");
  assert(slots.map((x) => x.day.kind[0]).join("")).toBe("WWWWWRWWWWWWRW");
  assert(slots[4]!.day.shift).toEqual({ start: 480, end: 1020, breaks: [{ start: 720, end: 780 }] });
  assert(slots[11]!.day.shift).toEqual({ start: 1200, end: 1740, breaks: [{ start: 1440, end: 1500 }] });
}, 60_000);

test("codes that write over the ones after them are taken back in one press, the typed text kept", async () => {
  await begin("ROTATION");
  const code = (n: number) => box(slot(n), t("attendancePatterns.slots.code", { n }));
  const way = (n: number) => button(slot(n), undo());
  await code(1).focus();
  await page.keyboard.type("D N O R");
  await page.keyboard.press("Tab");
  await expect(code(4)).toHaveValue("R");
  await expect(way(1)).toHaveCount(0);
  await code(1).fill("Day off");
  await page.keyboard.press("Tab");
  await expect(code(1)).toHaveValue("Day");
  await expect(code(2)).toHaveValue("off");
  await way(1).click();
  await expect(code(2)).toHaveValue("N");
  // Back in the field with what was typed; left as it is, it is refused and nothing is written over again.
  await expect(code(1)).toBeFocused();
  await expect(code(1)).toHaveValue("Day off");
  await page.keyboard.press("Tab");
  await expect(slot(1).getByText(t("attendancePatterns.slots.tooLong", { max: 4 }))).toBeVisible();
  await expect(code(2)).toHaveValue("N");
  await code(1).fill("D");
  await page.keyboard.press("Tab");
  await expect(way(1)).toHaveCount(0);
}, 60_000);

test("a cycle copied from two rows of a spreadsheet keeps every day, and each day goes with its code", async () => {
  await begin("ROTATION");
  const code = (n: number) => box(slot(n), t("attendancePatterns.slots.code", { n }));
  await code(1).fill("D E N O");
  await page.keyboard.press("Tab");
  for (const [n, hours] of [[1, "6-14"], [2, "14-22"], [3, "22-6"]] as const) {
    await kindOf(slot(n), "WORK");
    await box(slot(n), start()).fill(hours);
  }
  await kindOf(slot(4), "REST_DAY");
  await code(1).fill("");
  await code(1).focus();
  await paste(code(1), "D\tN\tE\r\nO\tO\tE\r\n");
  await expect(page.getByText(t("attendancePatterns.slots.cycle", { days: 6 }), { exact: true })).toBeVisible();
  const read = (n: number) => slot(n).evaluate((el) => [...el.querySelectorAll<HTMLInputElement>("input:not([type=radio]), input:checked")].slice(0, 3).map((x) => x.value).join(" "));
  assert(await Promise.all([1, 2, 3, 4, 5, 6].map(read))).toEqual(["D WORK 06:00", "N WORK 22:00", "E WORK 14:00", "O REST_DAY", "O REST_DAY", "E WORK 14:00"]);
  // Two different days under one code: a slot that gets it is left to be filled, and the code is named until it is.
  await kindOf(slot(5), "WEEKLY_HOLIDAY");
  await code(6).fill("O");
  await page.keyboard.press("Tab");
  const named = page.getByText(t("attendancePatterns.slots.twoDays", { codes: "O" }));
  await expect(named).toBeVisible();
  assert(await read(6)).toBe("O");
  await button(slot(6), undo()).click();
  await expect(named).toHaveCount(0);
  assert(await read(6)).toBe("O WORK 14:00");
  await code(6).fill("D");
  await page.keyboard.press("Tab");
  await expect(box(slot(6), start())).toHaveValue("06:00");
  await code(6).fill("O");
  await page.keyboard.press("Tab");
  await kindOf(slot(6), "REST_DAY");
  await expect(named).toHaveCount(0);
}, 60_000);

test("on a phone each example stands whole in its field, and the two boxes of a break at one height", async () => {
  await page.setViewportSize({ width: 390, height: 844 });
  await begin("ROTATION");
  const whole = (field: Locator) => field.evaluate((el: HTMLInputElement) => {
    const [style, pen] = [getComputedStyle(el), document.createElement("canvas").getContext("2d")!];
    pen.font = `${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
    // Not clientWidth, which some browsers give without the padding.
    const edges = [style.paddingLeft, style.paddingRight, style.borderLeftWidth, style.borderRightWidth].reduce((sum, x) => sum + parseFloat(x), 0);
    return el.placeholder !== "" && pen.measureText(el.placeholder).width <= el.offsetWidth - edges;
  });
  assert(await whole(box(slot(1), t("attendancePatterns.slots.code", { n: 1 })))).toBe(true);
  await pick(page, t("attendancePatterns.kind.WEEKLY"));
  const monday = weekday(0);
  assert(await whole(box(monday, start()))).toBe(true);
  assert(await whole(box(monday, from(1)))).toBe(true);
  const apart = async () => Math.round((await box(monday, from(1)).boundingBox())!.y - (await box(monday, to(1)).boundingBox())!.y);
  assert(await apart()).toBe(0);
  // With a button beside them the longer name takes two lines, and no room is left for the example of a list.
  await button(monday, t("attendancePatterns.day.breakAdd")).click();
  await expect(box(monday, from(1))).not.toHaveAttribute("placeholder");
  assert(await apart()).toBe(0);
  // An unreadable end has its line below.
  await box(monday, to(1)).fill("1x");
  await box(monday, end()).focus();
  await expect(monday.getByText(t("attendancePatterns.day.badClock"))).toHaveCount(1);
  assert(await apart()).toBe(0);
  // On a wide screen the day's own boxes stand at the height of the first break's, however many follow it.
  await page.setViewportSize({ width: 1440, height: 900 });
  assert(await Promise.all([start(), end(), to(1)].map(async (name) => Math.round((await box(monday, name).boundingBox())!.y - (await box(monday, from(1)).boundingBox())!.y)))).toEqual([0, 0, 0]);
}, 60_000);

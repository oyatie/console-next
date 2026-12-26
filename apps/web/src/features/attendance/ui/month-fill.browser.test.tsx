// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, test } from "vitest";
import { expect as browserExpect, type Page } from "@playwright/test";
import { t } from "@console/i18n";
import { fillText } from "../present";
import { december, noRecord, person, serveMonthTab, unrecorded, type Cell } from "./month-tab.browser-harness";

const tab = serveMonthTab(".cache/vite-month-fill-test");
const { open } = tab;
let page: Page;
beforeAll(() => { page = tab.page(); });

const grid = () => page.getByRole("grid", { name: t("attendanceRecords.grid.label"), exact: true });
const day = (name: string, date: string) => grid().getByRole("gridcell", { name: new RegExp(`^${name} ${date}`) });
const draftOf = (value: string) => new RegExp(` ${t("attendanceRecords.grid.draftOf", { value })}`);
const asScheduled = () => page.getByRole("button", { name: t("attendanceRecords.rail.asScheduled"), exact: true });

// Somebody clocked from 9 to 12 on a day planned from 9 to 18: recorded as scheduled it is paid whole, and nobody looks at
// it any more. Left out, the day keeps its question.
test("no way of recording many days as scheduled takes a day with clock times and no record", async () => {
  const clocked: Partial<Cell> = { ...noRecord, clocked: true, after_close: { owed: true, clocked_at: "2026-12-02T09:00:00Z", short_minutes: 300 } };
  await open("arrival=clean", 1280, undefined, december({ Kim: noRecord, Lee: clocked }));
  const left = t("attendance.fill.clocked", { count: 1 });
  const only = async (note: string) => {
    await browserExpect(page.getByRole("status").filter({ hasText: new RegExp(`^${note}`) })).toBeVisible();
    await browserExpect(grid().getByRole("gridcell", { name: t("attendanceRecords.grid.draftOf", { value: "=" }) })).toHaveCount(1);
    await browserExpect(day("Kim", "2026-12-01")).toHaveAccessibleName(new RegExp(t("attendanceRecords.grid.draftOf", { value: "=" })));
  };
  await day("Kim", "2026-12-01").click();
  await page.keyboard.press("Shift+ArrowDown");
  await page.keyboard.press("=");
  await only(fillText({ filled: 1, skipped: { clocked: 1 } }));
  await page.keyboard.press("ControlOrMeta+d");
  await only(left);
  await day("Lee", "2026-12-01").click();
  await page.keyboard.press("Shift+ArrowUp");
  await page.keyboard.press("ControlOrMeta+Enter");
  await only(left);
  await day("Kim", "2026-12-01").click();
  await page.evaluate(() => {
    const e = new ClipboardEvent("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(e, "clipboardData", { value: { getData: (type: string) => (type === "text/plain" ? "E-000001\t=\nGN-0101\t=" : "") } });
    document.activeElement?.dispatchEvent(e);
  });
  await page.getByRole("button", { name: t("attendanceRecords.paste.preview.accept", { cells: 2 }), exact: true }).click();
  await only(`${t("attendanceRecords.paste.matched", { rows: 2, matched: 2, missing: 0, locked: 0 })} · ${left}`);
});

// A half day of leave recorded as the whole shift is paid as worked, a typed day would lose what was typed, and the server
// refuses a day still to come, which holds up the save of all the others.
test("recording the days of a link as scheduled leaves half a day of leave, a day already typed and a day still to come", async () => {
  await page.clock.setFixedTime(new Date("2026-12-30T09:00:00+09:00"));
  const whole = person("2026-12", 9, "Choi", "ZZ-0009", true);
  const choi = { ...whole, cells: whole.cells.map((c) => (c.date === "2026-12-28" ? { ...c, half_leave: ["AM"] } : c)) };
  await open(`arrival=clean&row=${choi.employee_id}&from=2026-12-28&to=2026-12-31`, 1280, undefined, (m) => ({ ...unrecorded(m), people_total: 1, rows: [choi] }));
  await day("Choi", "2026-12-29").click();
  await page.keyboard.type("9-12");
  await page.keyboard.press("Enter");
  await day("Choi", "2026-12-28").click();
  for (let i = 0; i < 3; i += 1) await page.keyboard.press("Shift+ArrowRight");
  const left = (["leave", "drafted", "notOver"] as const).map((why) => t("attendance.fill.left", { why, count: 1 })).join(", ");
  for (const filled of [1, 0]) {
    await asScheduled().click();
    const note = t("attendance.fill.skipped", { done: t("attendanceRecords.fill.done", { filled }), reasons: left });
    await browserExpect(page.getByRole("status").filter({ hasText: note })).toBeVisible();
    await browserExpect(day("Choi", "2026-12-28")).not.toHaveAccessibleName(draftOf("="));
    await browserExpect(day("Choi", "2026-12-29")).toHaveAccessibleName(draftOf("9-12"));
    await browserExpect(day("Choi", "2026-12-30")).toHaveAccessibleName(draftOf("="));
    await browserExpect(day("Choi", "2026-12-31")).not.toHaveAccessibleName(draftOf("="));
  }
});

// Kim, first in the month, has no exception: the filter hides them, and a press on the first row shown is Lee's.
test("with a filter on, recording as scheduled drafts the days of the person shown", async () => {
  const kim = person("2026-12", 1, "Kim", "E-000001", true), lee = person("2026-12", 2, "Lee", "GN-0101", true);
  const missing = { ...lee, cells: lee.cells.map((c) => (c.date === "2026-12-01" ? { ...c, marks: ["NO_RECORD" as const] } : c)) };
  await open("arrival=clean", 1280, undefined, (m) => ({ ...unrecorded(m), rows: [kim, missing] }));
  const filter = page.getByRole("group", { name: t("attendance.monthConsole.filter.label") });
  await filter.getByRole("button", { name: new RegExp(`^${t("attendance.monthConsole.filter.issues")}`) }).click();
  await browserExpect(day("Kim", "2026-12-01")).toHaveCount(0);
  await day("Lee", "2026-12-01").click();
  await page.keyboard.press("Shift+ArrowRight");
  await asScheduled().click();
  await browserExpect(day("Lee", "2026-12-02")).toHaveAccessibleName(draftOf("="));
  await filter.getByRole("button", { name: t("home.inbox.filter.all"), exact: true }).click();
  await browserExpect(day("Kim", "2026-12-01")).not.toHaveAccessibleName(draftOf("="));
  await browserExpect(day("Kim", "2026-12-02")).not.toHaveAccessibleName(draftOf("="));
});

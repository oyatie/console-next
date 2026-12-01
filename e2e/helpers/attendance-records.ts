import { expect, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtMonth } from "@console/i18n/format";
import { shiftMonth } from "../../apps/web/src/ui/date/days";
import { apiOf } from "./api";
import { draftWeekly, openSchedule, type AttendanceEntry } from "./attendance";
import { chooseRadio, kstDate } from "../flows";
import { sheet } from "../sheet";

/**
 * A weekly 09–18 pattern assigned to the first workplace from 40 days ago, through the UI (S1 screens), so the
 * month timesheet has past work days to record.
 */
export async function officeSchedule(admin: Page, entry: AttendanceEntry = "direct") {
  await loadCatalog("ko");
  const viewsNav = admin.getByRole("navigation", { name: t("attendance.views"), exact: true });
  await openSchedule(admin, entry);
  await admin.getByRole("tab", { name: /근무 유형/ }).or(viewsNav.getByRole("button", { name: t("attendance.view.types"), exact: true })).click();
  const p = await draftWeekly(admin, "사무 09–18", ["09:00", "18:00", "12:00", "13:00"]);
  await p.getByRole("button", { name: "사무 09–18 추가" }).click();
  await admin.getByRole("tab", { name: "달력" }).or(viewsNav.getByRole("button", { name: t("attendance.view.calendar"), exact: true })).click();
  await admin.getByRole("button", { name: "이 범위에 근무 일정 지정" }).click();
  const s = sheet(admin, "근무 일정 지정");
  await s.getByRole("combobox", { name: /^근무 유형/ }).selectOption({ label: "사무 09–18" });
  await s.getByRole("textbox", { name: /^적용 시작일/ }).fill(kstDate(-40));
  await chooseRadio(s, /기본 일정/);
  await s.getByRole("button", { name: /에게 .+부터 적용$/ }).click();
  await expect(admin.getByRole("status").filter({ hasText: /적용했습니다/ })).toBeVisible();
}

/** A past work day of this month or the last (read from the server's own plan), and its month. */
export async function pastWorkDay(api: ReturnType<typeof apiOf>, employeeId: string) {
  for (const back of [0, 1]) {
    const month = kstDate(-back * 28).slice(0, 7);
    const pm = (await (await api(`/attendance/people/${employeeId}/month?month=${month}`)).json()) as { days: { date: string; plan: { kind: string } }[] };
    const days = pm.days.filter((d) => d.plan.kind === "WORK" && d.date < kstDate(0));
    if (days.length >= 2) return { month, date: days.at(-1)!.date, other: days.at(-2)!.date };
  }
  throw new Error("no past work day");
}

/**
 * The month timesheet of `month` (the month the tab opens on, or an earlier one). The tab opens on the address's
 * month, this month when it names none; each "이전 달" press then waits for the stepper to show the month it moved to,
 * in the product's own month format, so a press that cannot land fails at once instead of stepping past the month.
 */
export async function openMonth(admin: Page, month: string) {
  await loadCatalog("ko");
  await admin.getByRole("navigation", { name: t("attendance.tabs"), exact: true }).getByRole("link", { name: t("attendance.tab.month"), exact: true }).click();
  await expect(admin).toHaveURL(/[?&]tab=month(&|$)/);
  const period = admin.getByRole("group", { name: t("attendance.period.label"), exact: true });
  let shown = new URL(admin.url()).searchParams.get("month") ?? kstDate().slice(0, 7);
  if (month > shown) throw new Error(`openMonth steps back only: ${month} is after the ${shown} the tab opens on`);
  await expect(period.getByText(fmtMonth(shown), { exact: true })).toBeVisible();
  while (shown !== month) {
    const previous = period.getByRole("button", { name: t("attendanceRecords.toolbar.prevMonth"), exact: true });
    await expect(previous).toBeEnabled();
    await previous.click();
    shown = shiftMonth(shown, -1);
    await expect(period.getByText(fmtMonth(shown), { exact: true })).toBeVisible();
  }
  const grid = admin.getByRole("grid", { name: t("attendanceRecords.grid.label"), exact: true });
  await expect(grid).toBeVisible();
  return grid;
}

/** The grid cell of a person on a date (its accessible name starts with both). */
export const cellOf = (admin: Page, name: string, date: string) => admin.getByRole("gridcell", { name: new RegExp(`^${name} ${date}`) });

/** Paste tab-separated text into whatever has focus (the grid listens for the paste event). */
export async function pasteText(admin: Page, text: string) {
  await admin.evaluate((t) => {
    // Firefox keeps a synthetic event's DataTransfer empty, so the clipboard is the event's own getData (both browsers).
    const e = new ClipboardEvent("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(e, "clipboardData", { value: { getData: (type: string) => (type === "text/plain" ? t : "") } });
    document.activeElement?.dispatchEvent(e);
  }, text);
}


/** The save command and its count exist only while the board holds drafts. */
export async function expectDrafts(admin: Page, count: number) {
  const save = admin.getByRole("button", { name: "저장", exact: true });
  if (count === 0) await expect(save).toHaveCount(0);
  else {
    await expect(save).toBeVisible();
    await expect(admin.getByRole("status").filter({ hasText: new RegExp(`^저장 안 된 칸 ${count} `) })).toBeVisible();
  }
}

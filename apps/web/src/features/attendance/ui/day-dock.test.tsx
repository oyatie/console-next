// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
// oxlint-disable-next-line no-restricted-imports -- A refused person-month read is a transport refusal.
import { ApiError } from "@console/api";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { i18n, loadCatalog, t } from "@console/i18n";
import { fmtDateTime, fmtMinutes } from "@console/i18n/format";
import type { Day } from "../api";
import { SidePanelReadContext } from "../../../ui/side-panel/read-context";
import { queryPath } from "../../../lib/query";
import { monthText, refusalText } from "../present";
import { DayOpenPaneBody } from "./day-console-rail";
import { DayDock } from "./day-dock";
import { parts } from "./attendance-parts";

const state = vi.hoisted(() => ({ load: "ready" as "ready" | "loading" | "error" | "refused", missingDay: false, writer: true, approver: false, closed: false, hours: false }));
const day: Day = {
  date: "2026-10-06", plan: { kind: "REST_DAY", holiday_work: false }, marks: [],
  recognition: { recorded: 0, recognised: 0, regular: 0, approved: 0, early_unrecognised: 0, late_unrecognised: 0, late_in: 0, early_out: 0, away: 0, approval_unused: 0 },
};
// Someone who may not approve has their access loaded, without the attendance approval grant.
const access = () => ({ is_ops: false, entries: ([state.writer && "edit", state.approver && "approve"].filter(Boolean)).map(level => (
  { grant_id: "grant", domain: "attendance", level, enforcement: "ENFORCED", scope: { kind: "TENANT" } })) });
vi.mock("@tanstack/react-query", async original => ({ ...await original<typeof import("@tanstack/react-query")>(), useQueryClient: () => ({}), useMutation: () => ({ isPending: false, error: null }), useQuery: (q: Parameters<typeof queryPath>[0]) => queryPath(q) === "/api/v1/access/me" ? { isPending: false, error: null, data: access() } : queryPath(q).startsWith("/api/v1/access/") ? { isPending: true, error: null, data: undefined } : {
  isPending: state.load === "loading", error: state.load === "error" ? new Error("unavailable") : state.load === "refused" ? new ApiError(403, "forbidden", "", [], "day-ref") : null,
  data: state.load === "ready" ? { name: "Person", days: state.missingDay ? [] : [day], history: [], month_state: state.closed ? { state: "CLOSED", lock_id: "lock" } : { state: "OPEN" } } : undefined,
} }));
vi.mock("../../../lib/react/command", async original => ({ ...await original<typeof import("../../../lib/react/command")>(), useCommand: () => ({ isPending: false, error: null, mutate: () => {} }) }));
vi.mock("./hours-form", () => ({ HoursForm: ({ entry }: { entry: { id: string } | null }) => <output data-hours-form={entry?.id ?? "new"} /> }));
vi.mock("../../../lib/release-toggles", () => ({ useReleaseToggle: (name: string) => name === "attendance-declared-hours" && state.hours }));
vi.mock("@tanstack/react-router", async original => ({
  ...await original<typeof import("@tanstack/react-router")>(),
  Link: ({ children }: { children: ReactNode }) => <span>{children}</span>,
}));
let shut = "";
beforeAll(async () => { await loadCatalog("ko"); shut = t("attendanceRecords.card.closed", { month: monthText("2026-10") }); });
beforeEach(() => { state.load = "ready"; state.missingDay = false; state.writer = true; state.approver = false; state.closed = false; state.hours = false; delete day.entry; delete day.clock; delete day.clock_difference; delete day.kept; delete day.intervals; delete day.month_state; day.marks = []; });
const render = (own = false) => renderToStaticMarkup(<DayDock employeeId="person" date={day.date} own={own} onClose={() => {}} onRewrite={() => {}} onDone={() => {}} />);
/** The reason a verb itself carries: the text its button's aria-describedby names; undefined while it can be pressed. */
function reasonOf(html: string, label: string) {
  const button = [...html.matchAll(/<button\b([^>]*)>(.*?)<\/button>/g)].find((m) => m[2]!.replace(/<[^>]+>/g, "") === label);
  expect(button, label).toBeDefined();
  const id = button![1]!.match(/aria-describedby="([^"]+)"/)?.[1];
  return id === undefined ? undefined : html.match(new RegExp(`id="${id.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}">([^<]*)<`))?.[1];
}

test("clock times after the close say whether they need a decision, and the record can be kept with what it leaves out on screen", () => {
  day.clock = { in_minutes: 540, out_minutes: 1260 };
  const waiting = t("me.attendance.desk.state.UNCOUNTED");
  expect(render()).toContain(waiting);
  day.clock_difference = { owed: false, clocked_at: "2026-10-06T12:00:00Z" };
  expect(render()).toContain(t("attendanceClose.after.scheduled"));
  day.clock_difference = { ...day.clock_difference, left_out_minutes: 23 };
  expect(render()).toContain(`${t("attendanceClose.after.scheduled")} · ${t("attendanceClose.after.unpaid", { time: fmtMinutes(23) })}`);
  day.clock_difference = { owed: true, clocked_at: "2026-10-06T12:00:00Z", short_minutes: 300 };
  expect(render()).toContain(`${t("attendanceClose.after.owed")} · ${t("attendanceClose.after.short", { time: fmtMinutes(300) })}`);
  day.entry = { id: "entry", batch_id: "batch", kind: "TIMES", segments: [{ start: 540, end: 1080 }], source: "MANUAL", evidence_kind: "PAPER_SHEET", undone: false, created_at: "2026-10-06T00:30:00Z", created_by_name: "Clerk" };
  day.clock_difference = { owed: true, clocked_at: "2026-10-06T12:00:00Z", entry_id: "entry", left_out_minutes: 180, time_missing: true };
  state.closed = true;
  const keep = [t("attendanceClose.keep.action", { count: 1 }), t("attendanceClose.keep.leftOut", { time: fmtMinutes(180) }), t("attendanceClose.keep.unknown", { count: 1 })].join(" · ");
  expect(render()).toContain(t("attendanceClose.after.owed"));
  expect(render()).not.toContain(waiting);
  expect(reasonOf(render(), keep)).toBeUndefined();
  expect(render(true)).not.toContain(keep);
  day.kept = { by_name: "Clerk", at: "2026-10-07T00:30:00Z", clocked_at: day.clock_difference.clocked_at, left_out_minutes: 180 };
  delete day.clock_difference;
  expect(render()).toContain(`Clerk · ${fmtDateTime(day.kept.at)} · ${t("attendanceClose.keep.leftOut", { time: fmtMinutes(180) })}`);
  expect(render()).not.toContain(keep);
  expect(reasonOf(render(), t("uiReceipt.undoApplied"))).toBeUndefined();
});

test.each(["DECLARED", "TIMES"] as const)("the open minutes of a %s day are offered for approval only to an approver of someone else's row in an open month", kind => {
  day.entry = { id: "entry", batch_id: "batch", kind, segments: [], source: "MANUAL", evidence_kind: "PAPER_SHEET", undone: false, created_at: "2026-10-06T12:00:00Z", created_by_name: "Clerk" };
  day.recognition = { ...day.recognition, recognised: 600, regular: 480, outside_scheduled: 120, excess_open: 120, post_approved: 0 };
  const amount = t("attendance.overtime.press.amount", { count: 1, minutes: "2:00" });
  const [approve, cancel] = [t("attendance.overtime.press.POST_APPROVED", { amount }), t("attendance.overtime.press.undo.POST_APPROVED", { amount })];
  expect(render()).not.toContain(approve);
  state.approver = true;
  expect(render()).toContain(`>${approve}</button>`);
  expect(render()).not.toContain(cancel);
  expect(render(true)).not.toContain(approve);
  state.closed = true;
  expect(render()).toContain(shut);
  expect(render()).not.toContain(approve);
  state.closed = false;
  // Once approved, the same place takes it back, until the month closes.
  day.recognition = { ...day.recognition, excess_open: 0, post_approved: 120 };
  expect(render()).not.toContain(`>${approve}</button>`);
  expect(render()).toContain(`>${cancel}</button>`);
  state.closed = true;
  expect(render()).not.toContain(cancel);
});

test("a day is read-only by the close of its own workplace, and by the month's only where the server does not say", () => {
  const verb = t("attendanceRecords.day.rewrite");
  // Moved out of a closed workplace in mid-month: the month is closed, the day after the move is not.
  state.closed = true;
  day.month_state = { state: "OPEN" };
  expect(reasonOf(render(), verb)).toBeUndefined();
  day.month_state = { state: "CLOSED", lock_id: "lock" };
  expect(reasonOf(render(), verb)).toBe(shut);
  delete day.month_state;
  expect(reasonOf(render(), verb)).toBe(shut);
});

test("a closed day says so and leaves the way to change it to the banner, whatever closed it", () => {
  for (const month_state of [{ lock_id: "lock" }, { lock_id: null, no_period_lock: true }, { lock_id: null }]) {
    day.month_state = { state: "CLOSED", ...month_state };
    expect(reasonOf(render(), t("attendanceRecords.day.rewrite"))).toBe(shut);
  }
});

test("the own day nobody else may record is written, and its overtime still waits for somebody else", () => {
  const was = [state.approver, day.entry, day.recognition.excess_open] as const;
  state.approver = true;
  day.entry = { id: "entry", batch_id: "batch", kind: "TIMES", segments: [{ start: 540, end: 1200 }], source: "MANUAL", evidence_kind: "PAPER_SHEET", undone: false, created_at: "2026-10-06T12:00:00Z", created_by_name: "Clerk" };
  day.recognition.excess_open = 120;
  const press = t("attendance.overtime.press.POST_APPROVED", { amount: t("attendance.overtime.press.amount", { count: 1, minutes: "2:00" }) });
  const html = (alone: boolean) => renderToStaticMarkup(<DayDock employeeId="person" date={day.date} own={false} alone={alone} onClose={() => {}} onRewrite={() => {}} onDone={() => {}} />);
  expect(html(false)).toContain(press);
  expect(html(true)).not.toContain(press);
  expect(reasonOf(html(true), t("attendanceRecords.day.correct"))).toBeUndefined();
  [state.approver, day.entry, day.recognition.excess_open] = was;
});

test("the person-day dock offers exactly the three served tabs", () => {
  const html = render();
  expect(html.match(/role="tab"/g)).toHaveLength(3);
  for (const tab of ["day", "source", "history"] as const) expect(html).toContain(t(`attendanceRecords.day.tab.${tab}`));
  expect(html).not.toContain(`>${t("attendanceRecords.day.tab.week")}<`);
  expect(html).not.toContain("주 52시간 판정 · 승인 내역: 연동 예정");
  expect(html).toContain(t("attendanceRecords.day.rewrite"));
});

test("the hours other departments have of the week stand as one figure, only where there are any", () => {
  const label = t("attendanceRecords.day.weekElsewhere");
  expect(render()).not.toContain(label);
  day.week_elsewhere_minutes = 840;
  expect(render()).toMatch(new RegExp(`${label}(<[^>]+>)+14:00<`));
  delete day.week_elsewhere_minutes;
});

test("a missing day never falls back to future-screen copy", () => {
  state.missingDay = true;
  expect(render()).not.toContain("주 52시간 판정 · 승인 내역: 연동 예정");
});

test("a day without interval judgments omits the minute breakdown entirely", () => {
  expect(render()).not.toContain(t("attendanceOverview.day.minutes"));
});

test("loading keeps the loading state without tabs", () => {
  state.load = "loading";
  const html = render();
  expect(html).toContain(t("common.loading"));
  expect(html).not.toContain('role="tab"');
});

test("a failed read keeps its retry state without tabs", () => {
  state.load = "error";
  const html = render();
  expect(html).toContain(t("common.loadFailed.title"));
  expect(html).toContain(t("common.retry"));
  expect(html).not.toContain('role="tab"');
});


test("paid excess is shown separately from regular time without using approval as the pay test", () => {
  day.recognition = { ...day.recognition, recognised: 600, regular: 480,
    outside_scheduled: 120, excess_open: 120, prior_approved: 0, post_approved: 0,
    not_work: 0, over_cap: false, late_unrecognised: 999 };
  day.marks = ["UNAPPROVED_EXCESS"];
  const html = render();
  expect(html).toContain("10:00 · 소정 안 8:00");
  expect(html).toContain("2:00 · 미승인 초과 2:00");
  expect(html).toContain("승인이 없어도 근로시간으로 인정 · 마감 전에 처리");
  expect(html).not.toContain("인정하지 않은 체류");
});

test("the source sentence leaves unapproved excess to its own row", () => {
  day.entry = { id: "entry", batch_id: "batch", kind: "TIMES", segments: [{ start: 540, end: 1260 }], source: "MANUAL", evidence_kind: "PAPER_SHEET", undone: false, created_at: "2026-10-06T12:00:00Z", created_by_name: "담당자" };
  day.recognition = { ...day.recognition, recognised: 600, regular: 480, outside_scheduled: 120, excess_open: 120 };
  const html = render();
  expect(html).toContain("수기 기록으로 10:00 인정 · 소정근로 내 8:00");
  expect(html.match(/미승인 초과 2:00/g)).toHaveLength(1);
});

for (const [locale, labels] of [
  ["ko", ["소정근로", "근무 일정의 휴게", "사전 승인된 연장근로", "사후 승인된 연장근로", "사전 승인 없는 근로", "휴일근로", "근로 아님으로 확인", "근무 일정 없음"]],
  ["en", ["Scheduled work", "Scheduled break", "Overtime approved in advance", "Overtime approved afterwards", "Work without prior approval", "Holiday work", "Confirmed non-work", "No work schedule"]],
] as const) test(`interval reason codes have readable ${locale} labels`, async () => {
  await loadCatalog(locale);
  i18n.set(locale);
  const codes = ["SCHEDULED_WORK", "SCHEDULED_BREAK", "PRIOR_APPROVED_OVERTIME", "POST_APPROVED_OVERTIME", "OPEN_OVERTIME", "HOLIDAY_WORK", "CONFIRMED_NOT_WORK", "SCHEDULE_MISSING"] as const;
  day.intervals = codes.map((reason_code, i) => ({ start: i * 60, end: (i + 1) * 60, minutes: 60, category: "WORK", recognised: true, reason_code, rule_version: "ATTENDANCE_RECOGNITION_V1" }));
  try {
    const html = render();
    for (const label of labels) expect(html).toContain(label);
    for (const code of codes) expect(html).not.toContain(code);
  } finally {
    i18n.set("ko");
  }
});

test("Console day view: the person-day body inside the record pane adds no landmark of its own", async () => {
  await Promise.all(parts.map((fetched) => fetched()));
  const html = renderToStaticMarkup(<DayOpenPaneBody employeeId="person" date={day.date} own={false} mode="view" onModeChange={() => {}} onClose={() => {}} onSetNote={() => {}} />);
  expect(html.match(/role="tab"/g)).toHaveLength(3);
  expect(html).not.toContain("<aside");
});

test("a refused day pane says who can grant and offers the request, with the server's reason behind the disclosure", () => {
  state.load = "refused";
  const html = renderToStaticMarkup(
    <SidePanelReadContext value={true}>
      <DayDock employeeId="person" date={day.date} own={false} variant="pane" onClose={() => {}} onRewrite={() => {}} onDone={() => {}} />
    </SidePanelReadContext>,
  );
  // The screen beside the pane stays open: the refusal names the item, in its heading and its region.
  expect(html).toContain(`>${t("common.denied.panel")}</h2>`);
  expect(html).toContain(`aria-label="${t("common.denied.panel")}"`);
  expect(html).not.toContain(t("common.denied.title.plain"));
  expect(html).toContain(t("common.denied.request"));
  expect(html).toContain(t("common.denied.granters.unavailable"));
  expect(html).toContain(refusalText("forbidden")!);
  expect(html).not.toContain('role="tab"');
});

test("a refused docked day keeps the screen's refusal: the full card, not the item's", () => {
  state.load = "refused";
  const html = render();
  expect(html).toContain(`>${t("common.denied.title.plain")}</h2>`);
  expect(html).not.toContain(t("common.denied.panel"));
  expect(html).toContain(t("common.denied.request"));
  expect(html).toContain(refusalText("forbidden")!);
  expect(html).not.toContain('role="tab"');
});

test("hours as work lines are offered only while hours entry is released, and the day shows its classified minutes and typed break", () => {
  const verb = t("attendance.hours.open");
  expect(render()).not.toContain(verb);
  state.hours = true;
  expect(render()).toContain(verb);
  // A locked day keeps the verb with its own reason and never opens the form, even with the mode already set.
  const hoursMode = (own: boolean) => renderToStaticMarkup(<DayDock employeeId="person" date={day.date} own={own} mode="hours" onClose={() => {}} onRewrite={() => {}} onDone={() => {}} />);
  expect(reasonOf(render(), verb)).toBeUndefined();
  expect(reasonOf(render(true), verb)).toBe(t("attendanceRecords.grid.ownRow"));
  expect(hoursMode(true)).not.toContain("data-hours-form");
  state.closed = true;
  expect(reasonOf(render(), verb)).toBe(shut);
  expect(hoursMode(false)).not.toContain("data-hours-form");
  state.closed = false;
  expect(hoursMode(false)).toContain('data-hours-form="new"');
  state.hours = false;
  expect(hoursMode(false)).not.toContain("data-hours-form");
  state.hours = true;
  const pva = { scheduled_minutes: 0, actual_worked_minutes: 600, overtime_minutes: 120, night_minutes: 120, holiday_minutes: 600, variance_minutes: 600, source_provenance: "MANUAL:PAPER_SHEET",
    buckets: { plain: 0, night: 0, overtime: 0, overtime_night: 0, holiday: 480, holiday_night: 0, holiday_overtime: 0, holiday_overtime_night: 120 } };
  Object.assign(day, { planned_vs_actual: pva });
  expect(render()).toContain(`${t("attendance.hours.bucket.holiday")} 8:00 · ${t("attendance.hours.bucket.holiday_overtime_night")} 2:00`);
  day.entry = { id: "entry", batch_id: "batch", kind: "TIMES", segments: [{ start: 540, end: 1080 }], break_minutes: 60, source: "MANUAL", evidence_kind: "PAPER_SHEET", undone: false, created_at: "2026-10-06T12:00:00Z", created_by_name: "Clerk" };
  // The times stay as entered; the break a save filled in is shown beside them.
  expect(render()).toContain(t("attendance.hours.entry.withBreak", { value: "09:00–18:00", break: "1:00" }));
  delete (day as { planned_vs_actual?: unknown }).planned_vs_actual;
});

test("someone who may not write hours reads the day without its verbs", () => {
  expect(render()).toContain(t("attendanceRecords.day.rewrite"));
  // Deciding overtime is another right than writing hours.
  state.writer = false;
  state.approver = true;
  expect(render()).not.toContain(t("attendanceRecords.day.rewrite"));
});

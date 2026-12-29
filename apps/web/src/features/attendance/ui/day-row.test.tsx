// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { BoardRow } from "../api";
import { DayRow } from "./day-row";

vi.mock("@tanstack/react-router", () => ({ Link: ({ children }: { children: ReactNode }) => <span>{children}</span> }));
beforeAll(() => loadCatalog("ko"));
const grammarHintId = "board-grammar";
test("board status words stay visible and inputs describe the shared format hint", () => {
  const row: BoardRow = { employee_id: "person", name: "Person", own: false, month_state: { state: "OPEN" },
    day: { date: "2026-10-04", plan: { kind: "WORK", holiday_work: false }, marks: ["NO_RECORD"],
      recognition: { recorded: 0, recognised: 0, regular: 0, approved: 0, early_unrecognised: 0, late_unrecognised: 0, late_in: 0, early_out: 0, away: 0, approval_unused: 0 } } };
  const html = renderToStaticMarkup(<DayRow row={row} grammarHintId={grammarHintId} onDraft={() => {}} onOpen={() => {}} onAssign={() => {}} />);
  expect(html).toContain(`<strong>${t("attendanceRecords.mark.NO_RECORD")}`);
  expect(html).not.toContain(t("attendanceRecords.grammar.hint"));
  expect(html).toContain(`aria-describedby="${grammarHintId}"`);
  expect(html).toContain('maxLength="40"');
  expect(html).not.toContain(t("uiField.optional"));
  expect(html).not.toContain(`>${t("attendanceRecords.board.nextAction")}<`);
  expect(html).toContain(`role="group" aria-label="${t("attendanceRecords.board.nextActionFor", { name: row.name })}"`);
});

test("a row's open minutes are approved on the row, beside opening the day, and not in a closed month", () => {
  const press = { may: true, pending: false, told: null, error: null, reset: () => {}, decide: () => {} };
  const row: BoardRow = { employee_id: "person", name: "Person", own: false, month_state: { state: "OPEN" },
    day: { date: "2026-10-06", plan: { kind: "WORK", holiday_work: false }, marks: ["UNAPPROVED_EXCESS"],
      entry: { id: "entry", batch_id: "batch", kind: "TIMES", segments: [{ start: 540, end: 1220 }], source: "MANUAL", evidence_kind: "PAPER_SHEET", undone: false, created_at: "2026-10-06T12:00:00Z", created_by_name: "Clerk" },
      recognition: { recorded: 680, recognised: 620, regular: 480, approved: 0, early_unrecognised: 0, late_unrecognised: 140, late_in: 0, early_out: 0, away: 0, approval_unused: 0, excess_open: 140 } } };
  const html = () => renderToStaticMarkup(<DayRow row={row} press={press} grammarHintId={grammarHintId} onDraft={() => {}} onOpen={() => {}} onAssign={() => {}} />);
  const verb = `>${t("attendance.overtime.press.POST_APPROVED", { amount: t("attendance.overtime.press.amount", { count: 1, minutes: "2:20" }) })}</button>`;
  expect(html()).toContain(verb);
  expect(html()).toContain(t("attendanceRecords.board.open"));
  row.month_state = { state: "CLOSED", lock_id: "lock" };
  expect(html()).not.toContain(verb);
});

test.each(["LATE", "EARLY_OUT"] as const)("%s is named once in the status sentence", mark => {
  const row: BoardRow = { employee_id: "person", name: "Person", own: false, month_state: { state: "OPEN" },
    day: { date: "2026-10-04", plan: { kind: "WORK", holiday_work: false }, marks: [mark],
      recognition: { recorded: 0, recognised: 0, regular: 0, approved: 0, early_unrecognised: 0, late_unrecognised: 0, late_in: 5, early_out: 0, away: 0, approval_unused: 0 } } };
  const text = renderToStaticMarkup(<DayRow row={row} grammarHintId={grammarHintId} onDraft={() => {}} onOpen={() => {}} onAssign={() => {}} />).replace(/<[^>]*>/g, "");
  expect(text.split(t(`attendanceRecords.mark.${mark}`))).toHaveLength(2);
  expect(text).toContain("5분");
});

test("without the way to type or to give a schedule, a day is opened to be read", () => {
  const row: BoardRow = { employee_id: "person", name: "Person", own: false, month_state: { state: "OPEN" },
    day: { date: "2026-10-04", plan: { kind: "WORK", holiday_work: false }, marks: ["NO_RECORD"],
      recognition: { recorded: 0, recognised: 0, regular: 0, approved: 0, early_unrecognised: 0, late_unrecognised: 0, late_in: 0, early_out: 0, away: 0, approval_unused: 0 } } };
  const html = () => renderToStaticMarkup(<DayRow row={row} grammarHintId={grammarHintId} onOpen={() => {}} />);
  expect(html()).not.toContain("<input");
  expect(html()).toContain(t("attendanceRecords.board.open"));
  row.day.plan.kind = "NO_SCHEDULE";
  expect(html()).not.toContain(t("attendanceRecords.unscheduled.assign"));
  expect(html()).toContain(t("attendanceRecords.board.open"));
});

test("the own day is typed in place only where nobody else may record it", () => {
  const row: BoardRow = { employee_id: "person", name: "Person", own: true, month_state: { state: "OPEN" },
    day: { date: "2026-10-04", plan: { kind: "WORK", holiday_work: false }, marks: ["NO_RECORD"],
      recognition: { recorded: 0, recognised: 0, regular: 0, approved: 0, early_unrecognised: 0, late_unrecognised: 0, late_in: 0, early_out: 0, away: 0, approval_unused: 0 } } };
  const html = () => renderToStaticMarkup(<DayRow row={row} grammarHintId={grammarHintId} onDraft={() => {}} onOpen={() => {}} />);
  expect(html()).not.toContain("<input");
  expect(html()).not.toContain(t("attendanceRecords.grid.ownAlone"));
  Object.assign(row, { own: false, own_alone: true });
  expect(html()).toContain("<input");
  expect(html()).toContain(t("attendanceRecords.grid.ownAlone"));
});

test.each([
  ["at work", { entry: { kind: "CLOCK_IN_ONLY", segments: [{ start: 480, end: 481 }] } }, "attendanceRecords.board.out"],
  ["nothing recorded yet today", {}, "attendanceRecords.board.record"],
] as const)("%s: the time is typed in place, and nothing is marked as missing", (_, day, label) => {
  const row = { employee_id: "person", name: "Person", own: false, month_state: { state: "OPEN" },
    day: { date: "2026-10-04", plan: { kind: "WORK", holiday_work: false }, marks: [], recognition: { recorded: 0, recognised: 0 }, ...day } } as unknown as BoardRow;
  const html = renderToStaticMarkup(<DayRow row={row} grammarHintId={grammarHintId} onDraft={() => {}} onOpen={() => {}} onAssign={() => {}} />);
  expect(html).toContain(t(label, { name: "Person" }));
  expect(html).not.toContain("<strong>");
  expect(html).not.toContain(t("attendanceRecords.board.fine", { recognised: "0:00" }));
});

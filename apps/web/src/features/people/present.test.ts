import { beforeAll, expect, test } from "vitest";
import { i18n, loadCatalog, t } from "@console/i18n";
import { fmtMinutes } from "@console/i18n/format";
import type { ChangeRequest, LifecycleEvent } from "./api";
import { describeEvent, eventWhat, fmtDay, hrConfirmedTitle, nextEventText, pasteSkippedText, reasonText, receiptKey, subjectText, titleLine, titleSlots, valueText, withStay, workingDayText } from "./present";
import { employeeWarningText, placeText } from "./ui/register-text";

beforeAll(() => loadCatalog("ko"));

test("next-event text calls the first non-employed date retirement", () => {
  expect(nextEventText({ id: "exit", event_type: "TERMINATE", effective_date: "2026-10-31" } as Parameters<typeof nextEventText>[0])).toContain("2026. 11. 01.");
});

test("applied exit history states the derived retirement date", () => {
  const described = describeEvent(event({ event_type: "TERMINATE", effective_date: "2026-10-31", applied_at: "2026-11-01T00:00:05Z" }), "경계직원");
  expect(described.title).toContain("2026. 11. 01.자로 퇴직했습니다");
  expect(described.detail).toContain("2026. 11. 01.");
});

test("an exit whose reason the reader may not see says so, whatever became of it", () => {
  for (const state of ["APPLIED", "SCHEDULED", "APPLY_FAILED"] as const) {
    const { detail } = describeEvent(event({ event_type: "TERMINATE", state, comment: "", reason_withheld: true }), "Synthetic employee");
    expect(detail).toContain("2026. 10. 16.");
    expect(detail).toContain(t("exit.reason.withheld"));
  }
});

test.each(["APPLIED", "SCHEDULED", "CANCELLED", "APPLY_FAILED"] as const)("%s history keeps a future leave type readable", (state) => {
  const described = describeEvent(event({ event_type: "LEAVE_OF_ABSENCE", leave_type: "FUTURE_LEAVE", state }), "Synthetic employee");
  expect(described.detail).toContain("확인되지 않은 항목");
  expect(described.detail).not.toContain("FUTURE_LEAVE");
});

const event = (x: Partial<LifecycleEvent>): LifecycleEvent =>
  ({
    id: "e1",
    employee_id: "p1",
    event_type: "TRANSFER",
    to_status: "ACTIVE",
    state: "APPLIED",
    effective_date: "2026-10-15",
    comment: "사유",
    signoffs: {},
    created_by: "u1",
    created_by_name: "김인사",
    created_at: "2026-10-01T00:00:00Z",
    from_org_unit: "인사부",
    to_org_unit: "채용팀",
    ...x,
  }) as LifecycleEvent;

test("a history entry says whether the action was done, is waiting, was withdrawn or failed on its date", () => {
  expect(describeEvent(event({}), "정하늘")).toMatchObject({ title: "김인사님이 정하늘을 인사부에서 채용팀으로 전보했습니다" });
  const waiting = describeEvent(event({ state: "SCHEDULED" }), "정하늘");
  expect(waiting.title).toBe("김인사님이 정하늘을 채용팀으로 전보하도록 예약했습니다");
  expect(waiting.detail).toContain("시행 예정");
  expect(waiting.state?.label).toBe("효력 예정");
  const cancelled = describeEvent(event({ state: "CANCELLED", cancel_reason: "계획 변경", cancelled_by_name: "박팀장", cancelled_at: "2026-10-02T01:00:00Z" }), "정하늘");
  expect(cancelled.detail).toContain("박팀장님이");
  expect(cancelled.detail).toContain("취소 사유: 계획 변경");
  expect(describeEvent(event({ state: "CANCELLED", superseded_by: "e2" }), "정하늘").detail).toContain("새 예약으로 바뀌었습니다");
  // The server's (localized) reason reads as is; known codes without one read as catalog copy.
  expect(describeEvent(event({ state: "APPLY_FAILED", failure_code: "lifecycle_noop" }), "정하늘").detail).toContain("바뀔 것이 없었습니다");
  expect(describeEvent(event({ state: "APPLY_FAILED", failure_code: "invalid_transition", failure_reason: "휴직 중인 직원만 복직할 수 있습니다." }), "정하늘").detail).toContain("휴직 중인 직원만 복직할 수 있습니다.");
});

test("a scheduled action that took effect reads as applied on its date, credited to who scheduled it", () => {
  const applied = event({ applied_at: "2026-10-15T00:00:05Z", effective_date: "2026-10-15" });
  expect(describeEvent(applied, "정하늘").title).toBe("정하늘이 2026. 10. 15.자로 인사부에서 채용팀으로 전보되었습니다 (예약: 김인사님)");
});

test("the HR confirmation reads as an exit only once the exit applied; a failed one says it did not", () => {
  expect(hrConfirmedTitle("APPLIED")).toBe("exit.event.hrConfirmed");
  expect(hrConfirmedTitle(null)).toBe("exit.event.hrConfirmed"); // legacy case, recorded before event states
  expect(hrConfirmedTitle("SCHEDULED")).toBe("exit.event.hrConfirmed.scheduled");
  expect(hrConfirmedTitle("CANCELLED")).toBe("exit.event.hrConfirmed.scheduled");
  expect(hrConfirmedTitle("APPLY_FAILED")).toBe("exit.event.hrConfirmed.failed");
});

// ICU ko drops the weekday's parentheses once a year is shown; the sentence would read "21일 수입니다".
test("fmtDay keeps the ko weekday in parentheses for another year's date", () => {
  expect(fmtDay("2099-04-21")).toBe("2099. 04. 21. (화)");
});

test("typed wage warnings name their floor, while same-day notices explain namesakes", () => {
  const wage = employeeWarningText({ code: "pay_below_minimum_wage", employee_ids: [], floor_won: 2156880 });
  expect(wage).toContain("최저임금 미달");
  expect(wage).toContain("2,156,880");
  expect(wage).not.toContain("동명이인");
  expect(employeeWarningText({ code: "same_name_same_hire_date", employee_ids: [] })).toContain("이름과 입사일이 같은 직원");
});

test("placement paths lead with the one 법인명, its 약칭 secondary, whatever the certificate held", () => {
  const entity = { current: { name: "주식회사 가나테크", display_name: "GANATECH" }, workplaces: [], registrations: [] };
  const unit = { id: "u", name: "본사", kind: "SITE" };
  const option = { unit, entity: "주식회사 가나테크", entityRecord: entity, entityId: "e", workplaceId: "w", site: "본사" };
  expect(placeText([unit] as never, option as never)).toBe("주식회사 가나테크 · GANATECH › 본사");
  expect(placeText([unit] as never, { ...option, entityRecord: undefined } as never)).toBe("법인 미확인 › 본사");
});

test("pasteSkippedText names only non-zero skipped counts and matches the paste verb", async () => {
  expect(pasteSkippedText(null)).toBeNull();
  expect(pasteSkippedText({ readOnly: 0, outside: 0 })).toBeNull();
  expect(pasteSkippedText({ readOnly: 2, outside: 0 })).toBe("붙여넣지 못한 칸 · 읽기 전용 2칸");
  expect(pasteSkippedText({ readOnly: 0, outside: 1 })).toBe("붙여넣지 못한 칸 · 범위 밖 1칸");
  expect(pasteSkippedText({ readOnly: 2, outside: 1 })).toBe("붙여넣지 못한 칸 · 읽기 전용 2칸 · 범위 밖 1칸");
  expect(pasteSkippedText({ readOnly: 0, outside: 0, kept: 3 })).toBe("붙여넣지 못한 칸 · 가려진 기록 3칸(변경하려면 한 칸씩 입력)");
  try {
    await loadCatalog("en");
    i18n.set("en");
    expect(pasteSkippedText({ readOnly: 0, outside: 1 })).toBe("Not pasted · 1 outside the grid");
    expect(pasteSkippedText({ readOnly: 1, outside: 1 })).toBe("Not pasted · 1 read-only · 1 outside the grid");
    expect(pasteSkippedText({ readOnly: 0, outside: 0, kept: 1 })).toBe("Not pasted · 1 masked record (type in a cell to change it)");
    expect(pasteSkippedText({ readOnly: 0, outside: 0 }, ["Site", ""], ["Staff 2026"])).toBe("Not pasted · Site (column left out) · 1 column without a title · 1 row above the data: Staff 2026");
  } finally {
    i18n.set("ko");
  }
});

test("a requested phone the server sends as its mask reads as the mask", () => {
  expect(valueText("phone", "010-••••-0001")).toBe("010-••••-0001");
  expect(valueText("phone", "+821055550001")).toBe("010-5555-0001");
});

test("subjectText prefers server-joined subject fields with safe fallbacks", () => {
  const req = (over: Partial<ChangeRequest>) => ({ kind: "PROFILE_CORRECTION", subject_type: "EMPLOYEE", subject_id: "s1", payload: {}, ...over }) as ChangeRequest;
  expect(subjectText(req({ subject_name: "Alice", subject_number: "10587" }))).toBe("Alice (10587)");
  expect(subjectText(req({ subject_name: "Alice", subject_number: null }))).toBe("Alice (—)");
  expect(subjectText(req({ subject_name: "Alice", subject_number: "" }))).toBe("Alice (—)");
  expect(subjectText(req({ subject_name: null, subject_number: null }))).toBe(t("requests.subject.loading"));
  expect(subjectText(req({ subject_type: "USER_ACCOUNT", subject_name: "Bob" }))).toBe(`${t("requests.subject.USER_ACCOUNT")} · Bob`);
  expect(subjectText(req({ subject_type: "ORGANIZATION", subject_name: null }))).toBe(t("requests.subject.ORGANIZATION"));
});

test("reasonText localizes known request reason codes, maps unknown enums, and keeps free text", () => {
  expect(reasonText("DATA_ENTRY_ERROR")).toBe(t("requests.reason.DATA_ENTRY_ERROR"));
  expect(reasonText("SCOPE_ADJUSTMENT")).toBe(t("requests.reason.SCOPE_ADJUSTMENT"));
  expect(reasonText("NEW_ASSIGNMENT")).toBe(t("requests.reason.NEW_ASSIGNMENT"));
  expect(reasonText("DUPLICATE_CHECK")).toBe(t("requests.reason.DUPLICATE_CHECK"));
  expect(reasonText("SHIFT_POLICY")).toBe(t("requests.reason.SHIFT_POLICY"));
  expect(reasonText("REVIEWED")).toBe(t("requests.reason.REVIEWED"));
  expect(reasonText("OTHER")).toBe(t("requests.reason.OTHER"));
  expect(reasonText("FUTURE_UNKNOWN_CODE")).toBe(t("enum.unknown"));
  expect(reasonText("Verified by HR")).toBe("Verified by HR");
});

test("a contract row says its working day, or that it records none and the daily wage assumes a standard week", () => {
  const week = { weekly_minutes: 1920, daily_minutes: 480, scheduled_days_per_week: 4, weekly_paid_minutes: 384 };
  expect(workingDayText(week)).toBe(t("facts.contracts.day", { daily: fmtMinutes(480), days: 4, paid: fmtMinutes(384) }));
  // 6.4 hours paid off reads as 6 h 24 min, never a decimal hour.
  expect(fmtMinutes(384)).toBe(t("format.hoursMinutes", { hours: 6, minutes: 24 }));
  expect(workingDayText({ ...week, daily_minutes: null, scheduled_days_per_week: null, weekly_paid_minutes: null })).toBe(t("facts.contracts.dayNotRecorded"));
  // A contract with no working week (a service contract, a mandate) has no working day to state.
  expect(workingDayText({ weekly_minutes: null, daily_minutes: null, scheduled_days_per_week: null, weekly_paid_minutes: null })).toBeNull();
});

// A transfer that moves the person to another workplace (to_workplace_id) is a relocation: done, waiting or applied.
test.each([{}, { state: "SCHEDULED" }, { applied_at: "2026-10-15T00:00:05Z" }] as const)("a workplace move reads as a relocation, never a unit transfer (%o)", (x) => {
  const relocation = describeEvent(event({ ...x, to_workplace_id: "wp-2" }), "Synthetic employee").title;
  const transfer = describeEvent(event(x), "Synthetic employee").title;
  expect(relocation).toContain(t("lifecycle.menu.relocate"));
  expect(transfer).not.toContain(t("lifecycle.menu.relocate"));
  expect(relocation).not.toBe(transfer);
});

// A department moved to another workplace takes its people with it: the unit is the same on both sides, so it is named once.
test.each([{}, { applied_at: "2026-10-15T00:00:05Z" }] as const)("a relocation that keeps the unit names it once (%o)", (x) => {
  const title = describeEvent(event({ ...x, to_workplace_id: "wp-2", from_org_unit: "Unit A", to_org_unit: "Unit A" }), "Synthetic employee").title;
  expect(title.split("Unit A")).toHaveLength(2);
  expect(title).toContain(t("lifecycle.menu.relocate"));
});

// The usual first placement after an import: there is no department to come from.
test("a first department is told as a placement", () => {
  const first = event({ from_org_unit: "", to_org_unit: "Unit A" });
  expect(describeEvent(first, "Synthetic employee").title).toBe(t("people.event.PLACE", { actor: first.created_by_name!, name: "Synthetic employee", to: "Unit A" }));
  expect(eventWhat(first, () => undefined)).toBe("Unit A");
  expect(eventWhat(event({ from_org_unit: "Unit A", to_org_unit: "Unit A" }), () => undefined)).toBe("Unit A");
});

// Somebody who already had the department was given their place of work there: nobody went from X to X.
test.each([{}, { applied_at: "2026-10-15T00:00:05Z" }, { state: "SCHEDULED" }] as const)("a placement in the department somebody already had says so (%o)", (x) => {
  const title = describeEvent(event({ ...x, from_org_unit: "Unit A", to_org_unit: "Unit A" }), "Synthetic employee").title;
  expect(title.split("Unit A")).toHaveLength(2);
  expect(title).not.toContain(t("people.lifecycle.action.TRANSFER"));
});

test("the receipt of a workplace move names a relocation", () => {
  expect(receiptKey("TRANSFER", { event_type: "TRANSFER", to_workplace_id: "wp-2" })).toBe("lifecycle.receipt.RELOCATE");
  expect(receiptKey("TRANSFER", { event_type: "TRANSFER" })).toBe("lifecycle.receipt.TRANSFER");
  expect(receiptKey("PROMOTE", { event_type: "PROMOTE" })).toBe("lifecycle.receipt.PROMOTE");
  expect(t("lifecycle.receipt.RELOCATE", { name: "A", unit: "B" })).toContain(t("lifecycle.menu.relocate"));
});

test("a receipt says that the person stays in the present department, and only then", () => {
  expect(withStay("Recorded", { kept: [{ field: "org_unit", value: "Unit B" }] })).toBe(`Recorded · ${t("people.receipt.stays", { unit: "Unit B" })}`);
  expect(t("people.receipt.stays", { unit: "Unit B" })).toContain("Unit B");
  expect(withStay("Recorded", {})).toBe("Recorded");
});

test("a setup rescission and a setup cancellation read the setup label, never the raw code", () => {
  const rescind = describeEvent(event({ event_type: "RESCIND", reason_code: "SETUP_ENTRY", comment: "SETUP_ENTRY", voids_event_id: undefined }), "Synthetic employee");
  expect(rescind.detail).toContain(t("requests.reason.SETUP_ENTRY"));
  expect(rescind.detail).not.toContain("SETUP_ENTRY");
  const cancelled = describeEvent(event({ state: "CANCELLED", cancel_reason: "SETUP_ENTRY", cancelled_by_name: "Synthetic admin", cancelled_at: "2026-10-02T01:00:00Z" }), "Synthetic employee");
  expect(cancelled.detail).toContain(t("requests.reason.SETUP_ENTRY"));
  expect(cancelled.detail).not.toContain("SETUP_ENTRY");
});

test("a number not recorded with a registration says so by its kind, why, and that the card records it; an unknown outcome asks to check", async () => {
  const { ApiError } = await import("@console/api");
  const { missedNumberText } = await import("./ui/register-text");
  expect(missedNumberText({ kind: "ARC", error: new Error("passkey_cancelled") }))
    .toBe(t("register.rrn.missed", { kind: t("enum.idType.ARC"), reason: t("register.rrn.cancelled") }));
  // Another person holds the number: right after a registration that is most likely this person registered twice.
  expect(missedNumberText({ kind: "RRN", error: new ApiError(409, "rrn_in_use", "") }))
    .toBe(t("register.rrn.missed", { kind: t("enum.idType.RRN"), reason: t("register.rrn.inUse") }));
  expect(missedNumberText({ kind: "RRN", error: new ApiError(429, "rrn_record_rate_limited", "") }))
    .toBe(t("register.rrn.missed", { kind: t("enum.idType.RRN"), reason: t("empCard.rrn.error.rrn_record_rate_limited") }));
  expect(missedNumberText({ kind: "RRN", error: new ApiError(502, "http_502", "") })).toBe(t("register.rrn.unknown", { kind: t("enum.idType.RRN") }));
});

test("the title, position kind and grade are each their own slot, from the labels the read sends", () => {
  const all = { job_title_label: "Manager", position_kind_label: "Team Lead", grade_label: "G3", position: "Staff" };
  expect(titleSlots(all).map(slot => [slot.label, slot.value])).toEqual([
    [t("enum.jobTitleKind.TITLE"), "Manager"], [t("enum.jobTitleKind.POSITION"), "Team Lead"], [t("enum.jobTitleKind.GRADE"), "G3"],
  ]);
  expect(titleLine(all)).toBe("Manager · Team Lead · G3");
  // A grade never stands in for the title, and a free-text position the server did not send as the title is not read.
  expect(titleSlots({ grade_label: "G3", ...{ position: "Staff" } }).map(slot => slot.label)).toEqual([t("enum.jobTitleKind.GRADE")]);
  expect(titleLine({})).toBe("");
});

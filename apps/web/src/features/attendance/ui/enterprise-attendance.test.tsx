// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { signedDuration } from "../domain/minutes";
import { summarizeMonth } from "../domain/month-console-summary";
import {
  assertSoleHolderCloseStepUp, attestClose, confirmCloseWithGuard, importPunchBatch,
  type AttendanceCloseAttestation, type AttendanceMonthCloseItem, type AttendancePunchBatchImportReceipt,
  type ClosePreflightWithGuard, type CloseStepUpEnvelope, type GridRow,
} from "../api";
import { CloseConsoleActions } from "./close-console-actions";
import { CloseConfirmSheet } from "./close-console-sheets";
import { plannedVsActualSummaryText } from "../present";
import { PlannedVsActualCell } from "./planned-vs-actual-badge";
import { PunchImportSheet } from "./punch-import-sheet";
import { resolveStateSlot } from "../domain/state-slot-harness";

const postMock = vi.hoisted(() => vi.fn());
const boundStepUpMock = vi.hoisted(() => vi.fn());
const h = vi.hoisted(() => ({
  active: false, cursor: 0, slots: [] as unknown[],
  commands: [] as Array<{ run: (input: void, key: string) => Promise<unknown>; announce?: (res: unknown) => string }>,
  onFiles: null as null | ((files: File[]) => void),
  onChecks: null as null | ((next: string[]) => void),
  blocked: undefined as undefined | { reason: unknown },
}));

vi.mock("react", async (original) => {
  const actual = await original<typeof import("react")>();
  return { ...actual, useState: <T,>(initial: T | (() => T)) => resolveStateSlot(h, initial, actual.useState) };
});
vi.mock("../../../lib/react/command", async (original) => {
  const actual = await original<typeof import("../../../lib/react/command")>();
  return {
    ...actual,
    useCommand: <I, O>(opts: Parameters<typeof actual.useCommand<I, O>>[0]) => {
      if (!h.active) return actual.useCommand(opts);
      h.commands.push(opts as unknown as { run: (input: void, key: string) => Promise<unknown>; announce?: (res: unknown) => string });
      return { mutate: vi.fn(), mutateAsync: vi.fn(), reset: vi.fn(), check: vi.fn(), isPending: false, isSending: false, isChecking: false, isSuccess: false, isError: false, error: null, requestKey: undefined } as unknown as ReturnType<typeof actual.useCommand<I, O>>;
    },
  };
});
vi.mock("../../../ui/file-drop/file-drop", async (orig) => {
  const a = await orig<typeof import("../../../ui/file-drop/file-drop")>();
  return { ...a, FileDrop: (p: Parameters<typeof a.FileDrop>[0]) => { if (h.active) h.onFiles = p.onFiles; return a.FileDrop(p); } };
});
vi.mock("../../../ui/choice/checks", async (orig) => {
  const a = await orig<typeof import("../../../ui/choice/checks")>();
  return { ...a, Checks: (p: Parameters<typeof a.Checks>[0]) => { if (h.active) h.onChecks = p.onChange; return a.Checks(p); } };
});
vi.mock("../../../ui/composer/composer", async (orig) => {
  const a = await orig<typeof import("../../../ui/composer/composer")>();
  return { ...a, Composer: (p: Parameters<typeof a.Composer>[0]) => { if (h.active) h.blocked = p.blocked; return a.Composer(p); } };
});
vi.mock("@console/api", async (original) => ({
  ...(await original<typeof import("@console/api")>()),
  api: { POST: postMock, GET: vi.fn() },
  assertBoundPasskeyHash: boundStepUpMock,
}));
vi.mock("@tanstack/react-router", () => ({
  Link: ({ children, to }: { children: unknown; to: string }) => <span data-href={to}>{children as never}</span>,
  useRouter: () => undefined,
}));
vi.mock("../../../ui/sheet/sheet", () => ({
  Sheet: ({ title, children, actions, notice }: { title: string; children: unknown; actions?: unknown; notice?: unknown }) => (
    <section data-sheet-title={title}><h2>{title}</h2>{notice as never}{children as never}{actions as never}</section>
  ),
}));

beforeAll(() => loadCatalog("en"));
afterEach(() => {
  postMock.mockReset();
  boundStepUpMock.mockReset();
  Object.assign(h, { active: false, cursor: 0, slots: [], commands: [], onFiles: null, onChecks: null, blocked: undefined });
});

const wrap = (node: ReactElement) => renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>{node}</QueryClientProvider>);
const SAMPLE_DIGEST = "a".repeat(64);
const SAMPLE_HASH = "b".repeat(64);
const SAMPLE_ATTESTATION: AttendanceCloseAttestation = {
  id: "00000000-0000-0000-0000-0000000000aa", month: "2026-10-01", branch_scope: "00000000-0000-0000-0000-000000000001",
  attested_by: "00000000-0000-0000-0000-000000000002", state_digest: SAMPLE_DIGEST,
  attested_at: "2026-10-31T01:00:00Z", expires_at: "2026-11-01T01:00:00Z",
};
const EMPTY_COUNTS = { blocking: 0, decision: 0, info: 0 };
const makeReceipt = (overrides: Partial<AttendancePunchBatchImportReceipt>): AttendancePunchBatchImportReceipt => ({
  dry_run: true, committed: false, batch_id: undefined, filename: "punches.csv", source: "IMPORT", evidence_kind: "DEVICE_FILE",
  parsed_rows: 2, imported_cells: 0, unchanged_cells: 0, error_count: 0, errors: [], long_spans: [], closes: EMPTY_COUNTS, opens: EMPTY_COUNTS,
  ...overrides,
});

test("signedDuration and planned-vs-actual rendering stay in integer minutes", () => {
  expect(signedDuration(0)).toBe("0:00");
  expect(signedDuration(45)).toBe("+0:45");
  expect(signedDuration(-15)).toBe("-0:15");
  const pva = { scheduled_minutes: 480, actual_worked_minutes: 510, overtime_minutes: 30, night_minutes: 0, holiday_minutes: 0, variance_minutes: 30, source_provenance: "IMPORT:DEVICE_FILE" };
  const html = renderToStaticMarkup(<PlannedVsActualCell pva={pva} />);
  expect(html).toContain("8:30 / 8:00");
  expect(html).toContain("+0:30");
  expect(html).toContain(t("attendance.pva.source.IMPORT_DEVICE_FILE"));
  expect(plannedVsActualSummaryText(pva)).toContain("0:30");
});

test("summarizeMonth aggregates planned-vs-actual totals when provided by server", () => {
  const row = {
    employee_id: "emp-1", name: "Kim", employee_number: "E001", own: false, month_state: { state: "OPEN" },
    cells: [{ date: "2026-10-05", plan_kind: "WORK", recognised: 510, unrecognised: 0, not_worked: 0 }],
    totals: { recognised: 510, approved: 30, unrecognised: 0, outside_scheduled: 30, blocking: 0, decision: 0, planned_minutes: 480, overtime_minutes: 30, night_minutes: 15, holiday_minutes: 0, variance_minutes: 30 },
  } as unknown as GridRow;
  const summary = summarizeMonth([row], 1, ["2026-10-05"]);
  expect(summary).toMatchObject({ hasPlannedVsActual: true, scheduledMinutes: 480, actualWorkedMinutes: 510, overtimeMinutes: 30, nightMinutes: 15, varianceMinutes: 30 });
});

test("importPunchBatch, attestClose, assertSoleHolderCloseStepUp, and confirmCloseWithGuard forward hardened payloads", async () => {
  const ls = [{ employee_id: "00000000-0000-0000-0000-000000000010", work_date: "2026-10-15" }];
  postMock.mockResolvedValueOnce({ data: makeReceipt({ imported_cells: 2 }), response: new Response() });
  const receipt = await importPunchBatch({ filename: "punches.csv", content_base64: "YQ==", dry_run: true, confirmed_long_spans: ls }, "idem-key-1");
  expect(receipt.source).toBe("IMPORT");
  expect(postMock).toHaveBeenCalledWith("/api/v1/attendance/batches/import", {
    params: { header: { "Idempotency-Key": "idem-key-1" } },
    body: { filename: "punches.csv", content_base64: "YQ==", dry_run: true, confirmed_long_spans: ls },
  });

  postMock.mockResolvedValueOnce({ data: SAMPLE_ATTESTATION, response: new Response() });
  expect((await attestClose("2026-10", "branch-1")).id).toBe(SAMPLE_ATTESTATION.id);
  expect(postMock).toHaveBeenLastCalledWith("/api/v1/attendance/closes/attest", { body: { month: "2026-10", branch_scope: "branch-1" } });

  postMock.mockResolvedValueOnce({ data: { id: "close-1" }, response: new Response() });
  await confirmCloseWithGuard("2026-10", "branch-1", { second_attestation_id: SAMPLE_ATTESTATION.id });
  expect(postMock).toHaveBeenLastCalledWith("/api/v1/attendance/closes", {
    body: { month: "2026-10", branch_scope: "branch-1", attest: true, second_attestation_id: SAMPLE_ATTESTATION.id },
  });

  const stepUpBinding = { action_kind: "EXCEPTION_DECIDE" as const, object_id: "00000000-0000-0000-0000-000000000001", reason_key: "passkey_step_up_exception_decide" as const, replay_attempt: null, payload_hash: SAMPLE_HASH };
  const stepUpEnvelope: CloseStepUpEnvelope = { binding: stepUpBinding, assertion: { ceremony_id: "00000000-0000-0000-0000-0000000000cc", credential: {} } };
  boundStepUpMock.mockResolvedValueOnce(stepUpEnvelope);
  const envelope = await assertSoleHolderCloseStepUp(stepUpBinding);
  expect(boundStepUpMock).toHaveBeenCalledWith("EXCEPTION_DECIDE", stepUpBinding.object_id, SAMPLE_HASH);
  postMock.mockResolvedValueOnce({ data: { id: "close-2" }, response: new Response() });
  await confirmCloseWithGuard("2026-10", "branch-1", { step_up: envelope });
  expect(postMock).toHaveBeenLastCalledWith("/api/v1/attendance/closes", {
    body: { month: "2026-10", branch_scope: "branch-1", attest: true, step_up: stepUpEnvelope },
  });
});

test("CloseConsoleActions and CloseConfirmSheet render server-verified attestation, independent attest button, and bound sole-holder step-up UX", () => {
  const row: AttendanceMonthCloseItem = { branch_scope: "branch-1", closed: false, open_exceptions: 0, pending_leave: 0 };
  const base: ClosePreflightWithGuard = {
    month: "2026-10-01", branch_scope: "branch-1",
    checks: [{ key: "second_person_attestation", ok: false, warn: false, note: "second_person_required" }],
    can_close: false, self_prepared: true, other_close_holders: 2, second_person_required: true, sole_holder_step_up_required: false,
    state_digest: SAMPLE_DIGEST,
  };
  const actionsProps = { row, preflightError: null, preflightPending: false, onRunPreflight: () => {}, onAttest: () => {}, onOpenConfirm: () => {}, onOpenAmend: () => {} };
  const actionsHtml = wrap(<CloseConsoleActions {...actionsProps} activePreflight={base} />);
  expect(actionsHtml).toContain(t("attendance.close.guard.note.second_person_required"));
  expect(actionsHtml).toContain(t("attendance.close.guard.secondPersonBanner", { count: 2 }));
  expect(actionsHtml).not.toContain(t("attendance.close.guard.attestButton"));

  const independent: ClosePreflightWithGuard = { ...base, checks: [{ key: "second_person_attestation", ok: true, note: "independent_reviewer" }], can_close: true, self_prepared: false, second_person_required: false };
  expect(wrap(<CloseConsoleActions {...actionsProps} activePreflight={independent} />)).toContain(t("attendance.close.guard.attestButton"));

  const sheet2pBlockedHtml = wrap(<CloseConfirmSheet month="2026-10" branchScope="branch-1" scopeLabel="HQ" preflight={base} onClose={() => {}} />);
  expect(sheet2pBlockedHtml).not.toContain('<input type="text"');
  expect(sheet2pBlockedHtml).toContain(t("attendance.close.guard.secondPersonBanner", { count: 2 }));

  const attested: ClosePreflightWithGuard = { ...base, checks: [{ key: "second_person_attestation", ok: true, note: "second_person_attested" }], can_close: true, second_person_attestation: SAMPLE_ATTESTATION };
  expect(wrap(<CloseConfirmSheet month="2026-10" branchScope="branch-1" scopeLabel="HQ" preflight={attested} onClose={() => {}} />)).toContain(
    t("attendance.close.guard.attestationReady", { attester: SAMPLE_ATTESTATION.attested_by.slice(0, 8), digest: SAMPLE_DIGEST.slice(0, 8) }),
  );

  const sole: ClosePreflightWithGuard = {
    ...base, checks: [{ key: "second_person_attestation", ok: true, warn: true, note: "sole_holder_step_up_required" }],
    can_close: true, other_close_holders: 0, second_person_required: false, sole_holder_step_up_required: true,
    step_up_binding: { action_kind: "EXCEPTION_DECIDE", object_id: "00000000-0000-0000-0000-000000000001", reason_key: "passkey_step_up_exception_decide", replay_attempt: null, payload_hash: SAMPLE_HASH },
  };
  expect(wrap(<CloseConfirmSheet month="2026-10" branchScope="branch-1" scopeLabel="HQ" preflight={sole} onClose={() => {}} />)).toContain(t("attendance.close.guard.soleHolderVerifyButton"));

  const punchHtml = wrap(<PunchImportSheet onClose={() => {}} />);
  expect(punchHtml).toContain(t("attendance.punchImport.title"));
  expect(punchHtml).toContain(t("attendance.punchImport.previewAction"));
});

test("PunchImportSheet blocks mixed-validity batches, gates long spans via Checks, and handles refused vs recorded commits honestly", async () => {
  h.active = true;
  const onImported = vi.fn();
  const renderSheet = () => { h.cursor = 0; h.commands = []; return wrap(<PunchImportSheet onClose={() => {}} onImported={onImported} />); };
  const sampleFile = new File(["employee_number,work_date,clock_in,clock_out\nE-101,2026-10-15,05:00,23:00\n"], "punches.csv", { type: "text/csv" });

  renderSheet();
  expect(h.blocked?.reason).toBe(t("attendance.punchImport.missingFile"));
  h.onFiles!([sampleFile]);
  renderSheet();
  expect(h.blocked?.reason).toBe(t("attendance.punchImport.previewAction"));

  // Mixed-validity preview: warning banner (not recorded), commit blocked, source_rows rendered.
  postMock.mockResolvedValueOnce({
    data: makeReceipt({
      parsed_rows: 3, imported_cells: 2, error_count: 2,
      errors: [
        { row_number: 4, source_rows: [4, 7], code: "spans_overlap", message: "overlap" },
        { row_number: 4, source_rows: [4], code: "spans_overlap", message: "second issue" },
      ],
    }),
    response: new Response(),
  });
  await h.commands[0]!.run(undefined, "preview-key-1");
  const mixedHtml = renderSheet();
  expect(mixedHtml).toContain('data-tone="warn"');
  expect(mixedHtml).not.toContain(t("uiReceipt.recorded"));
  expect(mixedHtml).toContain("4, 7");
  expect(h.blocked?.reason).toBe(t("attendance.punchImport.resolveErrorsFirst", { count: 2 }));

  // Long-span preview -> operator confirms via Checks -> re-preview forwards confirmed_long_spans.
  const empId = "00000000-0000-0000-0000-000000000099";
  const longItem = { employee_id: empId, employee_number: "E-101", work_date: "2026-10-15", value: "05:00-23:00", span_minutes: 1080, threshold_minutes: 960, source_rows: [5, 8], confirmed: false };
  postMock.mockResolvedValueOnce({
    data: makeReceipt({ error_count: 1, errors: [{ row_number: 5, source_rows: [5, 8], code: "span_too_long", message: "span_too_long" }], long_spans: [longItem] }),
    response: new Response(),
  });
  await h.commands[0]!.run(undefined, "preview-key-2");
  const longHtml = renderSheet();
  expect(longHtml).toContain(t("attendance.punchImport.longSpansTitle"));
  expect(h.blocked?.reason).toBe(t("attendance.punchImport.confirmLongSpansFirst", { count: 1 }));

  h.onChecks!([`${empId}:2026-10-15`]);
  renderSheet();
  expect(h.blocked?.reason).toBe(t("attendance.punchImport.repreviewLongSpans"));

  postMock.mockResolvedValueOnce({
    data: makeReceipt({ imported_cells: 1, error_count: 0, long_spans: [{ ...longItem, confirmed: true }] }),
    response: new Response(),
  });
  await h.commands[0]!.run(undefined, "preview-key-3");
  expect(postMock).toHaveBeenLastCalledWith("/api/v1/attendance/batches/import", {
    params: { header: { "Idempotency-Key": "preview-key-3" } },
    body: expect.objectContaining({ dry_run: true, confirmed_long_spans: [{ employee_id: empId, work_date: "2026-10-15" }] }),
  });
  const readyHtml = renderSheet();
  expect(readyHtml).toContain('data-tone="info"');
  expect(readyHtml).not.toContain(t("uiReceipt.recorded"));
  expect(h.blocked).toBeUndefined();

  // Refused commit -> role="alert", never Receipt recorded, never onImported.
  const refusedReceipt = makeReceipt({ dry_run: false, committed: false, error_count: 1, errors: [{ row_number: 5, source_rows: [5, 8], code: "entry_month_closed", message: "closed" }] });
  postMock.mockResolvedValueOnce({ data: refusedReceipt, response: new Response() });
  await h.commands[1]!.run(undefined, "commit-key-refused");
  expect(onImported).not.toHaveBeenCalled();
  expect(h.commands[1]!.announce?.(refusedReceipt)).toBe(t("attendance.punchImport.refusedReceipt", { errors: 1 }));
  const refusedHtml = renderSheet();
  expect(refusedHtml).toContain('role="alert"');
  expect(refusedHtml).not.toContain(t("uiReceipt.recorded"));

  // 0-change no-op commit -> role="alert", never Receipt recorded or onImported.
  const noopReceipt = makeReceipt({ dry_run: false, committed: false, unchanged_cells: 1, error_count: 0 });
  postMock.mockResolvedValueOnce({ data: noopReceipt, response: new Response() });
  await h.commands[1]!.run(undefined, "commit-key-noop");
  expect(onImported).not.toHaveBeenCalled();
  expect(h.commands[1]!.announce?.(noopReceipt)).toBe(t("attendance.punchImport.noChangesApplied"));
  const noopHtml = renderSheet();
  expect(noopHtml).toContain('role="alert"');
  expect(noopHtml).not.toContain(t("uiReceipt.recorded"));

  // Applied commit -> Receipt recorded and onImported invoked.
  const appliedReceipt = makeReceipt({ dry_run: false, committed: true, batch_id: "00000000-0000-0000-0000-000000000777", imported_cells: 1, error_count: 0 });
  postMock.mockResolvedValueOnce({ data: appliedReceipt, response: new Response() });
  await h.commands[1]!.run(undefined, "commit-key-ok");
  expect(onImported).toHaveBeenCalledTimes(1);
  expect(onImported).toHaveBeenCalledWith(appliedReceipt);
  const okHtml = renderSheet();
  expect(okHtml).toContain(t("uiReceipt.recorded"));
  expect(okHtml).toContain(t("attendance.punchImport.appliedReceipt", { saved: 1, skipped: 0 }));
});

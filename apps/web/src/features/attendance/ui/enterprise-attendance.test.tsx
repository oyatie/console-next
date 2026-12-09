// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { signedDuration } from "../domain/minutes";
import { summarizeMonth } from "../domain/month-console-summary";
import {
  confirmCloseWithGuard,
  importPunchBatch,
  type AttendanceMonthCloseItem,
  type ClosePreflightWithGuard,
  type GridRow,
} from "../api";
import { CloseConsoleActions } from "./close-console-actions";
import { CloseConfirmSheet } from "./close-console-sheets";
import { plannedVsActualSummaryText } from "../present";
import { PlannedVsActualCell } from "./planned-vs-actual-badge";
import { PunchImportSheet } from "./punch-import-sheet";

const postMock = vi.hoisted(() => vi.fn());
vi.mock("@console/api", async (original) => ({
  ...(await original<typeof import("@console/api")>()),
  api: { POST: postMock, GET: vi.fn() },
  assertPasskey: vi.fn(),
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
afterEach(() => postMock.mockReset());

const wrap = (node: ReactElement) =>
  renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>{node}</QueryClientProvider>);

test("signedDuration and planned-vs-actual rendering stay in integer minutes", () => {
  expect(signedDuration(0)).toBe("0:00");
  expect(signedDuration(45)).toBe("+0:45");
  expect(signedDuration(-15)).toBe("-0:15");

  const pva = {
    scheduled_minutes: 480,
    actual_worked_minutes: 510,
    overtime_minutes: 30,
    night_minutes: 0,
    holiday_minutes: 0,
    variance_minutes: 30,
    source_provenance: "IMPORT:DEVICE_FILE",
  };
  const html = renderToStaticMarkup(<PlannedVsActualCell pva={pva} />);
  expect(html).toContain("8:30 / 8:00");
  expect(html).toContain("+0:30");
  expect(html).toContain(t("attendance.pva.source.IMPORT_DEVICE_FILE"));
  expect(plannedVsActualSummaryText(pva)).toContain("0:30");
});

test("summarizeMonth aggregates planned-vs-actual totals when provided by server", () => {
  const row = {
    employee_id: "emp-1",
    name: "Kim",
    employee_number: "E001",
    own: false,
    month_state: { state: "OPEN" },
    cells: [{ date: "2026-10-05", plan_kind: "WORK", recognised: 510, unrecognised: 0, not_worked: 0 }],
    totals: {
      recognised: 510,
      approved: 30,
      unrecognised: 0,
      outside_scheduled: 30,
      blocking: 0,
      decision: 0,
      planned_minutes: 480,
      overtime_minutes: 30,
      night_minutes: 15,
      holiday_minutes: 0,
      variance_minutes: 30,
    },
  } as unknown as GridRow;
  const summary = summarizeMonth([row], 1, ["2026-10-05"]);
  expect(summary.hasPlannedVsActual).toBe(true);
  expect(summary.scheduledMinutes).toBe(480);
  expect(summary.actualWorkedMinutes).toBe(510);
  expect(summary.overtimeMinutes).toBe(30);
  expect(summary.nightMinutes).toBe(15);
  expect(summary.varianceMinutes).toBe(30);
});

test("importPunchBatch and confirmCloseWithGuard forward expected payloads", async () => {
  postMock.mockResolvedValueOnce({
    data: {
      batch_id: "batch-1",
      dry_run: true,
      filename: "punches.csv",
      source: "IMPORT",
      evidence_kind: "DEVICE_FILE",
      parsed_rows: 2,
      imported_cells: 2,
      unchanged_cells: 0,
      error_count: 0,
      errors: [],
      closes: { total: 0, recognised: 0, decision: 0, blocking: 0 },
      opens: { total: 0, recognised: 0, decision: 0, blocking: 0 },
    },
    response: new Response(),
  });
  const receipt = await importPunchBatch(
    { filename: "punches.csv", content_base64: "YQ==", dry_run: true },
    "idem-key-1",
  );
  expect(receipt.source).toBe("IMPORT");
  expect(postMock).toHaveBeenCalledWith("/api/v1/attendance/batches/import", {
    params: { header: { "Idempotency-Key": "idem-key-1" } },
    body: { filename: "punches.csv", content_base64: "YQ==", dry_run: true },
  });

  postMock.mockResolvedValueOnce({ data: { id: "close-1" }, response: new Response() });
  await confirmCloseWithGuard("2026-10", "branch-1", {
    second_attester_user_id: "00000000-0000-0000-0000-000000000002",
  });
  expect(postMock).toHaveBeenLastCalledWith("/api/v1/attendance/closes", {
    body: {
      month: "2026-10",
      branch_scope: "branch-1",
      attest: true,
      second_attester_user_id: "00000000-0000-0000-0000-000000000002",
    },
  });
});

test("CloseConsoleActions and CloseConfirmSheet render 2nd-person and sole-holder guard UX", () => {
  const row: AttendanceMonthCloseItem = {
    branch_scope: "branch-1",
    closed: false,
    open_exceptions: 0,
    pending_leave: 0,
  };
  const secondPersonPreflight: ClosePreflightWithGuard = {
    month: "2026-10-01",
    branch_scope: "branch-1",
    checks: [{ key: "second_person_attestation", ok: false, warn: false, note: "second_person_required" }],
    can_close: false,
    self_prepared: true,
    other_close_holders: 2,
    second_person_required: true,
    sole_holder_step_up_required: false,
  };
  const actionsHtml = wrap(
    <CloseConsoleActions
      row={row}
      activePreflight={secondPersonPreflight}
      preflightError={null}
      preflightPending={false}
      onRunPreflight={() => {}}
      onOpenConfirm={() => {}}
      onOpenAmend={() => {}}
    />,
  );
  expect(actionsHtml).toContain(t("attendance.close.guard.note.second_person_required"));
  expect(actionsHtml).toContain(t("attendance.close.guard.secondPersonBanner", { count: 2 }));

  const sheet2pHtml = wrap(
    <CloseConfirmSheet
      month="2026-10"
      branchScope="branch-1"
      scopeLabel="HQ"
      preflight={secondPersonPreflight}
      onClose={() => {}}
    />,
  );
  expect(sheet2pHtml).toContain(t("attendance.close.guard.secondAttesterField"));

  const soleHolderPreflight: ClosePreflightWithGuard = {
    ...secondPersonPreflight,
    checks: [{ key: "second_person_attestation", ok: true, warn: true, note: "sole_holder_step_up_required" }],
    can_close: true,
    other_close_holders: 0,
    second_person_required: false,
    sole_holder_step_up_required: true,
  };
  const sheetSoleHtml = wrap(
    <CloseConfirmSheet
      month="2026-10"
      branchScope="branch-1"
      scopeLabel="HQ"
      preflight={soleHolderPreflight}
      onClose={() => {}}
    />,
  );
  expect(sheetSoleHtml).toContain(t("attendance.close.guard.soleHolderVerifyButton"));

  const punchHtml = wrap(<PunchImportSheet onClose={() => {}} />);
  expect(punchHtml).toContain(t("attendance.punchImport.title"));
  expect(punchHtml).toContain(t("attendance.punchImport.previewAction"));
});

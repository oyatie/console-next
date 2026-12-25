// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { todayKst } from "../../../lib/pure/today";
import { signedDuration } from "../domain/minutes";
import { summarizeMonth } from "../domain/month-console-summary";
import {
  attendanceImportSummaryQuery,
  importPunchBatch,
  type AttendancePunchBatchImportReceipt,
  type GridRow,
} from "../api";
import { plannedVsActualSummaryText, refusalText } from "../present";
import { PlannedVsActualCell } from "./planned-vs-actual-badge";
import { ImportApplySection } from "./import-console-sections";
import { ImportConsoleView } from "./import-console-view";
import { PunchImportSheet } from "./punch-import-sheet";
import { resolveStateSlot } from "../domain/state-slot-harness";

const postMock = vi.hoisted(() => vi.fn());
const getMock = vi.hoisted(() => vi.fn());
const h = vi.hoisted(() => ({
  active: false, cursor: 0, slots: [] as unknown[],
  commands: [] as Array<{ run: (input: unknown, key: string) => Promise<unknown>; announce?: (res: unknown) => string; sent: File[] }>,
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
      const sent: File[] = [];
      h.commands.push({ ...(opts as unknown as (typeof h.commands)[number]), sent });
      return { mutate: (input: File) => sent.push(input), mutateAsync: vi.fn(), reset: vi.fn(), check: vi.fn(), isPending: false, isSending: false, isChecking: false, isSuccess: false, isError: false, error: null, requestKey: undefined } as unknown as ReturnType<typeof actual.useCommand<I, O>>;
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
  api: { POST: postMock, GET: getMock },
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
  Object.assign(h, { active: false, cursor: 0, slots: [], commands: [], onFiles: null, onChecks: null, blocked: undefined });
});

const wrap = (node: ReactElement) => renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>{node}</QueryClientProvider>);
const EMPTY_COUNTS = { blocking: 0, decision: 0, info: 0 };
const makeReceipt = (overrides: Partial<AttendancePunchBatchImportReceipt>): AttendancePunchBatchImportReceipt => ({
  dry_run: true, committed: false, batch_id: undefined, filename: "punches.csv", source: "IMPORT", evidence_kind: "DEVICE_FILE",
  parsed_rows: 2, imported_cells: 0, unchanged_cells: 0, error_count: 0, errors: [], long_spans: [], unnamed_rows: 0, closes: EMPTY_COUNTS, opens: EMPTY_COUNTS,
  ...overrides,
});

test("signedDuration and planned-vs-actual rendering stay in integer minutes", () => {
  expect(signedDuration(30)).toBe("+0:30");
  expect(signedDuration(0)).toBe("0:00");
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

test("importPunchBatch forwards hardened payload and PunchImportSheet renders title and preview", async () => {
  const ls = [{ employee_id: "00000000-0000-0000-0000-000000000010", work_date: "2026-10-15" }];
  postMock.mockResolvedValueOnce({ data: makeReceipt({ imported_cells: 2 }), response: new Response() });
  const receipt = await importPunchBatch({ filename: "punches.csv", content_base64: "YQ==", dry_run: true, confirmed_long_spans: ls }, "idem-key-1");
  expect(receipt.source).toBe("IMPORT");
  expect(postMock).toHaveBeenCalledWith("/api/v1/attendance/batches/import", {
    params: { header: { "Idempotency-Key": "idem-key-1" } },
    body: { filename: "punches.csv", content_base64: "YQ==", dry_run: true, confirmed_long_spans: ls },
  });

  const punchHtml = wrap(<PunchImportSheet onClose={() => {}} />);
  expect(punchHtml).toContain(t("attendance.punchImport.title"));
});

test("PunchImportSheet blocks mixed-validity batches, gates long spans via Checks, and handles refused vs recorded commits honestly", async () => {
  h.active = true;
  const onImported = vi.fn();
  const renderSheet = () => { h.cursor = 0; h.commands = []; return wrap(<PunchImportSheet onClose={() => {}} onImported={onImported} />); };
  const sampleFile = new File(["employee_number,work_date,clock_in,clock_out\nE-101,2026-10-15,05:00,23:00\n"], "punches.csv", { type: "text/csv" });

  renderSheet();
  expect(h.blocked?.reason).toBe(t("attendance.punchImport.missingFile"));
  h.onFiles!([sampleFile]);
  expect(h.commands[0]!.sent).toEqual([sampleFile]);
  renderSheet();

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
  await h.commands[0]!.run(sampleFile, "preview-key-1");
  const mixedHtml = renderSheet();
  expect(mixedHtml).toContain('data-tone="warn"');
  expect(mixedHtml).not.toContain(t("uiReceipt.recorded"));
  expect(mixedHtml).toContain("4, 7");
  expect(mixedHtml).toContain(t("attendance.punchImport.foundHeld", { rows: 3, held: 2 }));
  expect(h.blocked?.reason).toBe(t("attendance.punchImport.correctFile"));

  const empId = "00000000-0000-0000-0000-000000000099";
  const longItem = { employee_id: empId, employee_number: "E-101", employee_name: "Kim Hana", work_date: "2026-10-15", value: "05:00-23:00", span_minutes: 1080, threshold_minutes: 960, source_rows: [5, 8], confirmed: false };
  postMock.mockResolvedValueOnce({
    data: makeReceipt({ error_count: 1, errors: [{ row_number: 5, source_rows: [5, 8], code: "span_too_long", message: "span_too_long" }], long_spans: [longItem] }),
    response: new Response(),
  });
  await h.commands[0]!.run(sampleFile, "preview-key-2");
  const longHtml = renderSheet();
  expect(longHtml).toContain(t("attendance.punchImport.longSpansTitle"));
  expect(longHtml).toContain("E-101 Kim Hana · 2026-10-15");
  expect(longHtml).not.toContain(t("attendance.punchImport.errorsTitle"));
  expect(h.blocked?.reason).toBe(t("attendance.punchImport.confirmLongSpansFirst"));

  h.onChecks!([`${empId}:2026-10-15`]);
  const readyHtml = renderSheet();
  expect(h.blocked).toBeUndefined();
  expect(readyHtml).toContain('data-tone="info"');
  expect(readyHtml).toContain(t("attendance.punchImport.foundReady", { rows: 2, held: 0 }));
  expect(readyHtml).not.toContain(t("attendance.punchImport.declaredKept"));

  postMock.mockResolvedValueOnce({
    data: makeReceipt({ parsed_rows: 5, imported_cells: 1, declared_kept: [{ employee_id: empId, employee_number: "E-101", employee_name: "Kim Hana", work_date: "2026-10-16", value: "09:00-18:00", source_rows: [9] }] }),
    response: new Response(),
  });
  await h.commands[0]!.run(sampleFile, "preview-key-kept");
  const keptHtml = renderSheet();
  expect(keptHtml).toContain(t("attendance.punchImport.declaredKept"));
  expect(keptHtml).toContain(t("attendance.punchImport.keptPunches"));
  expect(keptHtml).toContain("09:00-18:00");
  // A row listed as not applied is not among those that can be.
  expect(keptHtml).toContain(t("attendance.punchImport.foundSome", { rows: 5, ready: 4 }));
  expect(keptHtml).not.toContain(t("attendance.punchImport.foundReady", { rows: 5 }));
  postMock.mockResolvedValueOnce({
    data: makeReceipt({ imported_cells: 1, error_count: 0, long_spans: [{ ...longItem, confirmed: true }] }),
    response: new Response(),
  });
  await h.commands[0]!.run(sampleFile, "preview-key-4");
  renderSheet();
  expect(readyHtml).not.toContain(t("uiReceipt.recorded"));
  expect(h.blocked).toBeUndefined();

  const refusedReceipt = makeReceipt({ dry_run: false, committed: false, error_count: 1, errors: [{ row_number: 5, source_rows: [5, 8], code: "entry_month_closed", message: "closed" }] });
  postMock.mockResolvedValueOnce({ data: refusedReceipt, response: new Response() });
  await h.commands[1]!.run(sampleFile, "commit-key-refused");
  expect(postMock).toHaveBeenLastCalledWith("/api/v1/attendance/batches/import", {
    params: { header: { "Idempotency-Key": "commit-key-refused" } },
    body: expect.objectContaining({ dry_run: false, confirmed_long_spans: [{ employee_id: empId, work_date: "2026-10-15" }] }),
  });
  expect(onImported).not.toHaveBeenCalled();
  expect(h.commands[1]!.announce?.(refusedReceipt)).toBe(t("attendance.punchImport.refusedReceipt"));
  const refusedHtml = renderSheet();
  expect(refusedHtml).toContain('role="alert"');
  expect(refusedHtml).not.toContain(t("uiReceipt.recorded"));

  const noopReceipt = makeReceipt({ dry_run: false, committed: false, unchanged_cells: 1, error_count: 0 });
  postMock.mockResolvedValueOnce({ data: noopReceipt, response: new Response() });
  await h.commands[1]!.run(sampleFile, "commit-key-noop");
  expect(onImported).not.toHaveBeenCalled();
  expect(h.commands[1]!.announce?.(noopReceipt)).toBe(t("attendance.punchImport.noChangesApplied"));
  const noopHtml = renderSheet();
  expect(noopHtml).toContain('role="alert"');
  expect(noopHtml).not.toContain(t("uiReceipt.recorded"));

  const appliedReceipt = makeReceipt({ dry_run: false, committed: true, batch_id: "00000000-0000-0000-0000-000000000777", imported_cells: 1, error_count: 0 });
  postMock.mockResolvedValueOnce({ data: appliedReceipt, response: new Response() });
  await h.commands[1]!.run(sampleFile, "commit-key-ok");
  expect(onImported).toHaveBeenCalledTimes(1);
  expect(onImported).toHaveBeenCalledWith(appliedReceipt);
  const okHtml = renderSheet();
  expect(okHtml).toContain('data-tone="ok"');
  expect(okHtml).toContain(t("attendance.punchImport.appliedReceipt", { saved: 1 }));
});

test("a held punch row names its row and the reason, and the columns not read are named", async () => {
  h.active = true;
  const renderSheet = () => { h.cursor = 0; h.commands = []; return wrap(<PunchImportSheet onClose={() => {}} />); };
  renderSheet();
  h.onFiles!([new File(["x"], "punches.csv", { type: "text/csv" })]);
  renderSheet();
  const person = { name: "Kim Hana", employee_number: "1024" };
  const errors = [
    { row_number: 41, source_rows: [41], code: "employee_name_mismatch", message: "server text", employee_number: "1024", employee_name: "Park Doyun", person },
    { row_number: 42, source_rows: [42], code: "employee_number_mismatch", message: "server text", employee_number: "2048", person },
    { row_number: 43, source_rows: [43], code: "spans_overlap", message: "server text", employee_number: "2048" },
  ];
  postMock.mockResolvedValueOnce({ data: makeReceipt({ error_count: 3, errors, unread_columns: ["Terminal", "note"], unnamed_rows: 2 }), response: new Response() });
  await h.commands[0]!.run(new File(["x"], "punches.csv"), "preview-key-held");
  const html = renderSheet();
  const reasons = [t("attendance.import.numberOf", { name: "Kim Hana" }), t("attendance.import.idOf", { name: "Kim Hana 1024" }), refusalText("spans_overlap")];
  for (const [i, reason] of reasons.entries()) {
    expect(html).toContain(`>${41 + i}</td>`);
    expect(html).toContain(`>${reason}</td>`);
  }
  expect(html).toContain(">Park Doyun</td>");
  expect(html).not.toContain("server text");
  expect(html).toContain(t("attendance.punchImport.unreadColumns", { columns: "Terminal, note" }));
  expect(html).toContain(t("attendance.import.unnamedRows", { rows: 2 }));
});

test("applying the attendance import shows what it held, the days already there and one receipt for both", async () => {
  h.active = true;
  const client = new QueryClient();
  getMock.mockResolvedValueOnce({ data: { items: [], total: 0, limit: 20, offset: 0 }, response: new Response() });
  await client.prefetchQuery(attendanceImportSummaryQuery());
  const renderPage = () => {
    h.cursor = 0;
    h.commands = [];
    return renderToStaticMarkup(<QueryClientProvider client={client}><ImportConsoleView /></QueryClientProvider>);
  };
  const answer = async (step: number, input: unknown, data: unknown) => {
    postMock.mockResolvedValueOnce({ data, response: new Response() });
    const result = await h.commands[step]!.run(input, "key");
    return { html: renderPage(), result };
  };
  const row = (source_row: number, name: string) => ({ source_sheet: "csv", source_row, source_key: `k${source_row}`, code: "employee_name_mismatch", message: "server text", employee_number: `E-${source_row}`, employee_name: name });
  renderPage();
  const file = new File(["x"], "days.csv", { type: "text/csv" });
  h.onFiles!([file]);
  renderPage();

  const preview = await answer(0, { file, start: `${todayKst().slice(0, 7)}-01`, end: todayKst() }, { run_id: "run-1", columns: [], unnamed_rows: 2 });
  expect(preview.html).toContain(t("attendance.import.unnamedRows", { rows: 2 }));
  const counts = { duplicate_rows: 0, missing_employee_rows: 0, ambiguous_employee_rows: 0 };
  const check = { ...counts, run_id: "run-1", input_rows: 6, ready_rows: 3, error_rows: 1, already_applied_rows: 2, row_errors: [row(2, "Park Doyun")] };
  const dry = await answer(1, "run-1", check);
  expect(dry.html).toContain(t("attendance.import.kpi.applied"));
  expect(dry.html).toContain("E-2 Park Doyun");

  // Somebody was renamed in between, so applying holds one more row than the check did.
  const applied = await answer(2, check, { run_id: "run-1", inserted: 1, skipped: 1, error_rows: 2, already_applied_rows: 2, skipped_rows: [row(2, "Park Doyun"), row(3, "Lee Seo")] });
  const receipt = t("attendance.import.appliedReceipt", { inserted: 1, held: 2, there: 3 });
  expect(receipt).toMatch(/^Applied 1 rows? · 2 rows left out for errors · 3 rows already applied$/);
  expect(applied.html).toContain(receipt);
  expect(h.commands[2]!.announce?.(applied.result)).toBe(receipt);
  expect(applied.html).toContain("E-3 Lee Seo");
  expect(t("attendance.import.appliedReceipt", { inserted: 4, held: 0, there: 0 })).toBe("Applied 4 rows");
});

test("the attendance import names a held row's person from the file and whose number it is", () => {
  const row = {
    source_sheet: "csv", source_row: 2, source_key: "k", code: "employee_name_mismatch", message: "server text",
    employee_number: "1024", employee_name: "Park Doyun", person: { name: "Kim Hana", employee_number: "1024" },
  };
  const html = renderToStaticMarkup(
    <ImportApplySection readyRows={1} errorRows={1} allErrors={[row]} filteredErrors={[row]} ack={[]} onAckChange={vi.fn()} canApply={false} applyBlockReason={null} pending={false} onApply={vi.fn()} />,
  );
  expect(html).toContain("1024 Park Doyun");
  expect(html).toContain(t("attendance.import.numberOf", { name: "Kim Hana" }));
  expect(html).not.toContain("server text");
});

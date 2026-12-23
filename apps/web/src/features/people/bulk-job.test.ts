// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { api } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { jobText, submitExitJob, type BulkJob } from "../../reference/bulk-job/api";
import { selectionQuery, submitCancelJob } from "./api/bulk-cancel";

const cancelJobText = (job: BulkJob) => jobText(job, "crud.bulkCancel");

beforeAll(() => loadCatalog("ko"));

/** A registration cancel job of 1,029 people as the server reads it, in `state`, with any counts given. */
const job = (state: BulkJob["state"], counts: Partial<BulkJob> = {}): BulkJob => ({
  id: "job-1", act: "setup_delete", state, total: 1029, done: 0, refused: 0, failed: 0, pending: 1029,
  created_at: new Date().toISOString(), started_at: null,
  finished_at: state === "queued" || state === "running" || state === "stopping" ? null : new Date().toISOString(), ...counts,
});

// One request for any number of people: the server answers with the job (202), and the same key answers the same job.
test("a cancel is submitted once, as a job under the intent's key", async () => {
  const post = vi.spyOn(api, "POST").mockImplementation((async () => ({ data: job("queued"), response: new Response(null, { status: 202 }) })) as never);
  try {
    const body = { selection: { query: { search: "kim" }, exclude_employee_ids: ["x"], expected_count: 1029, expected_roster_stamp: "a".repeat(64) } };
    expect((await submitCancelJob(body, "cancel-intent-key-0001")).id).toBe("job-1");
    expect(post).toHaveBeenCalledTimes(1);
    expect(post).toHaveBeenLastCalledWith("/api/v1/employees/setup-deletes", { params: { header: { Prefer: "respond-async", "Idempotency-Key": "cancel-intent-key-0001" } }, body });
  } finally { post.mockRestore(); }
});

// An exit for 1,029 people is one request too, never cut into pieces in the browser: the job reports them in batches.
test("an exit of any size is submitted once, as a job under the intent's key", async () => {
  const post = vi.spyOn(api, "POST").mockImplementation((async () => ({ data: job("queued", { act: "exit_report" }), response: new Response(null, { status: 202 }) })) as never);
  try {
    const items = Array.from({ length: 1029 }, (_, i) => ({ employee_id: `person-${i}` }));
    const body = { effective_exit_date: "2026-12-31", site_manager_note: "closing", items };
    expect((await submitExitJob(body, "exit-intent-key-00001")).act).toBe("exit_report");
    expect(post).toHaveBeenCalledTimes(1);
    expect(post).toHaveBeenLastCalledWith("/api/v1/hr/exit-cases/bulk", { params: { header: { Prefer: "respond-async", "Idempotency-Key": "exit-intent-key-00001" } }, body });
  } finally { post.mockRestore(); }
});

// An exit job speaks of reports, not cancels, and its own end reasons read as text.
test("an exit job's progress and receipt use the exit's words", () => {
  const exit = (state: BulkJob["state"], counts: Partial<BulkJob> = {}) => job(state, { act: "exit_report", ...counts });
  expect(jobText(exit("running", { done: 400, refused: 20 }), "crud.bulkExit")).toBe(t("crud.bulkExit.progress", { done: 420, total: 1029 }));
  expect(jobText(exit("failed", { done: 480, refused: 2, pending: 547, error: { code: "forbidden", message: "" } }), "crud.bulkExit"))
    .toBe(`${t("crud.bulkExit.done", { ok: 480, refused: 2 })} · ${t("crud.bulkExit.rest.refused", { count: 547, reason: t("crud.bulkExit.refusal.forbidden") })}`);
});

// The server resolves a select-all from the roster's own filter: lists go as the query string writes them, and the
// list's paging and order are not part of who is picked.
test("a select-all cancel sends the roster's filter as the server reads it", () => {
  expect(selectionQuery({ search: "kim", status: ["ACTIVE", "ON_LEAVE"], employment_type: ["REGULAR"], in_probation: true, sort: "-hire_date", limit: 50, as_of: undefined }))
    .toEqual({ search: "kim", status: "ACTIVE,ON_LEAVE", employment_type: "REGULAR", in_probation: true });
});

// A job that ended early names what became of the people it never reached: stopped, or left by the refusal that ended it.
test("a stopped, failed or cancelled job's receipt says what became of the people not reached", () => {
  const counted = t("crud.bulkCancel.done", { ok: 480, refused: 2 });
  expect(cancelJobText(job("stopped", { done: 480, refused: 2, pending: 547 })))
    .toBe(`${counted} · ${t("crud.bulkCancel.rest.stopped", { count: 547 })}`);
  expect(cancelJobText(job("failed", { done: 480, refused: 2, pending: 547, error: { code: "phase_not_setup", message: "" } })))
    .toBe(`${counted} · ${t("crud.bulkCancel.rest.refused", { count: 547, reason: t("crud.bulkCancel.refusal.phase_not_setup") })}`);
  // The job's own end reasons read as text too, not as their codes.
  for (const code of ["bulk_job_wait_expired", "bulk_job_authority_changed", "bulk_job_batch_failed", "bulk_job_principal_unreadable", "forbidden"] as const) {
    expect(cancelJobText(job("failed", { done: 480, refused: 2, pending: 547, error: { code, message: code } })))
      .toBe(`${counted} · ${t("crud.bulkCancel.rest.refused", { count: 547, reason: t(`crud.bulkCancel.refusal.${code}`) })}`);
  }
  expect(cancelJobText(job("done", { done: 1027, failed: 2, pending: 0 })))
    .toBe(`${t("crud.bulkCancel.done", { ok: 1027, refused: 0 })} · ${t("crud.bulkCancel.failed", { count: 2 })}`);
  expect(cancelJobText(job("cancelled"))).toBe(t("crud.bulkCancel.cancelled"));
});

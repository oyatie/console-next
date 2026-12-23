// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, unwrap } from "@console/api";
import type { components } from "@console/api/schema";
import { isMessageId, t } from "@console/i18n";
import { cursorRead, get } from "../../lib/query";
import { refusalText } from "../crud/present";

export type BulkJob = components["schemas"]["EmployeeBulkJob"];
type ExitBody = components["schemas"]["BulkReportExitCasesRequest"];
/** The acts sent as jobs, and the copy each speaks in. */
export type JobAct = { act: "setup_delete"; copy: "crud.bulkCancel" } | { act: "exit_report"; copy: "crud.bulkExit" };
export const CANCEL_JOBS: JobAct = { act: "setup_delete", copy: "crud.bulkCancel" };
export const EXIT_JOBS: JobAct = { act: "exit_report", copy: "crud.bulkExit" };

/** Each act's words for its job, by literal id, so the catalog check sees every one in use. */
export const JOB_WORDS = {
  "crud.bulkCancel": {
    queued: "crud.bulkCancel.queued", progress: "crud.bulkCancel.progress", stopping: "crud.bulkCancel.stopping",
    cancelled: "crud.bulkCancel.cancelled", done: "crud.bulkCancel.done", failed: "crud.bulkCancel.failed",
    restRefused: "crud.bulkCancel.rest.refused", restStopped: "crud.bulkCancel.rest.stopped",
    stop: "crud.bulkCancel.stop", refused: "crud.bulkCancel.refused",
    refusal: (code: string) => `crud.bulkCancel.refusal.${code}`,
  },
  "crud.bulkExit": {
    queued: "crud.bulkExit.queued", progress: "crud.bulkExit.progress", stopping: "crud.bulkExit.stopping",
    cancelled: "crud.bulkExit.cancelled", done: "crud.bulkExit.done", failed: "crud.bulkExit.failed",
    restRefused: "crud.bulkExit.rest.refused", restStopped: "crud.bulkExit.rest.stopped",
    stop: "crud.bulkExit.stop", refused: "crud.bulkExit.refused",
    refusal: (code: string) => `crud.bulkExit.refusal.${code}`,
  },
} as const;

/**
 * One exit, the same for each picked person, reported as one job on the server, any number: by id, or by the roster's
 * filter bound to the people and the count the dialog showed. The same key answers the same job.
 */
export const submitExitJob = (body: ExitBody, key: string) =>
  unwrap(api.POST("/api/v1/hr/exit-cases/bulk", { params: { header: { Prefer: "respond-async", "Idempotency-Key": key } }, body })) as Promise<BulkJob>;

/** The caller's jobs of one act, working ones first: a screen finds a running one, or the last receipt, after leaving and coming back. */
export const jobsQuery = (act: JobAct["act"]) => get("/api/v1/employees/bulk-jobs", { params: { query: { act } } });

/**
 * Reads a job until it ends, a little less often each time (1 s growing to 5 s), handing each read to `seen`: for a
 * flow that must go on only once everyone has been reached, where an open sheet holds the live events back.
 * shortcut: the reads go on after the screen is left, until the job ends; pass a signal if a long job makes that matter.
 */
export async function untilEnded(job: BulkJob, seen: (job: BulkJob) => void, wait = (ms: number) => new Promise((done) => setTimeout(done, ms))) {
  let delay = 1000;
  while (jobActive(job)) {
    await wait(delay);
    delay = Math.min(Math.round(delay * 1.5), 5000);
    job = await unwrap(api.GET("/api/v1/employees/bulk-jobs/{job_id}", { params: { path: { job_id: job.id } } }));
    seen(job);
  }
  return job;
}

const REFUSED_PAGE = 50;
const REFUSED = "/api/v1/employees/bulk-jobs/{job_id}/items";
/** Everyone a job refused, with why, a page at a time in the server's order; keyed by the job, so two jobs never share pages. */
export const refusedPages = (id: string) =>
  cursorRead(REFUSED, { job_id: id, state: "refused", limit: REFUSED_PAGE }, (cursor, signal) =>
    unwrap(api.GET(REFUSED, { params: { path: { job_id: id }, query: { state: "refused", limit: REFUSED_PAGE, cursor } }, signal })));

/** Everyone a job refused, every page of the server's cursor at its largest page size: the refused list's file. */
export async function allRefused(id: string) {
  const items: components["schemas"]["EmployeeBulkJobItem"][] = [];
  let cursor: string | undefined;
  do {
    const page = await unwrap(api.GET(REFUSED, { params: { path: { job_id: id }, query: { state: "refused", limit: 500, cursor } } }));
    items.push(...page.items);
    // A cursor that does not move would read the same page for ever.
    cursor = page.next_cursor && page.next_cursor !== cursor ? page.next_cursor : undefined;
  } while (cursor);
  return items;
}

/**
 * The refused list's file rows: employee number, name and why for each person the reader may see, then one line per
 * reason counting those whose name is not shown (outside the reader's grants, or no longer on file).
 */
export function refusedCsvRows(items: readonly components["schemas"]["EmployeeBulkJobItem"][], copy: JobAct["copy"]) {
  const why = (item: (typeof items)[number]) => jobRefusalText(copy, item.code) ?? item.message ?? t("crud.refused.unknown");
  const unnamed = new Map<string, number>();
  const rows: string[][] = [];
  for (const item of items) {
    if (item.name) rows.push([item.employee_number ?? "", item.name, why(item)]);
    else unnamed.set(why(item), (unnamed.get(why(item)) ?? 0) + 1);
  }
  for (const [reason, count] of unnamed) rows.push(["", t("crud.bulkJob.csvUnnamed", { count }), reason]);
  return rows;
}

/** Finishes the batch in hand and stops (a job not started yet is cancelled). */
export const stopJob = (id: string) => unwrap(api.POST("/api/v1/employees/bulk-jobs/{job_id}/stop", { params: { path: { job_id: id } } }));

/** Whether a job is still at work: its progress shows, its receipt waits. */
export const jobActive = (job: BulkJob) => job.state === "queued" || job.state === "running" || job.state === "stopping";

/** The job a line follows: one at work over one waiting, either over the newest receipt. */
export const featuredJob = (items: readonly BulkJob[]) =>
  items.find((j) => j.state === "running" || j.state === "stopping") ?? items.find(jobActive) ?? items[0];

/** An ended job that did not reach everyone: a new attempt starts from a fresh read, never by following it again. */
export const incompleteJob = (job: BulkJob) => !jobActive(job) && (job.state !== "done" || job.done !== job.total);

/** A person a bulk job left in place, with the server's refusal code (its copy names the way out). */
export type BulkJobRefusal = { id: string; name: string; code?: string; message?: string };

/** A bulk act's words for a refusal code: its own copy first, then the shared end-refusal copy. */
export const jobRefusalText = (copy: JobAct["copy"], code: string | undefined) => {
  const id = JOB_WORDS[copy].refusal(code ?? "");
  return isMessageId(id) ? t(id) : refusalText(code);
};

/** What a screen says of a job: its progress while it works, then its receipt, naming the people it never reached. */
export function jobText(job: BulkJob, copy: JobAct["copy"]) {
  const answered = job.done + job.refused + job.failed;
  const w = JOB_WORDS[copy];
  switch (job.state) {
    case "queued":
      return t(w.queued, { total: job.total });
    case "running":
      return t(w.progress, { done: answered, total: job.total });
    case "stopping":
      return t(w.stopping, { done: answered, total: job.total });
    case "cancelled":
      return t(w.cancelled);
  }
  const parts = [t(w.done, { ok: job.done, refused: job.refused })];
  if (job.failed > 0) parts.push(t(w.failed, { count: job.failed }));
  if (job.pending > 0 && job.state === "failed") {
    const reason = jobRefusalText(copy, job.error?.code) ?? job.error?.message ?? t("crud.refused.unknown");
    parts.push(t(w.restRefused, { count: job.pending, reason }));
  } else if (job.pending > 0) parts.push(t(w.restStopped, { count: job.pending }));
  return parts.join(" · ");
}

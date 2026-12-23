// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, vi } from "vitest";
import { api } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { allRefused, featuredJob, incompleteJob, jobRefusalText, refusedCsvRows, untilEnded, type BulkJob } from "./api";

const job = (state: BulkJob["state"], done: number): BulkJob => ({
  id: "job-1", act: "exit_report", state, total: 300, done, refused: 0, failed: 0, pending: 300 - done,
  created_at: "2026-12-17T00:00:00Z", started_at: null, finished_at: state === "done" ? "2026-12-17T00:00:09Z" : null,
});

// A flow that goes on only once everyone is reached reads its job until it ends, less often as it waits, and sees each read.
test("a job is read until it ends, each wait longer up to five seconds", async () => {
  const reads = [job("running", 110), job("running", 220), job("done", 300)];
  const get = vi.spyOn(api, "GET").mockImplementation((async () => ({ data: reads.shift(), response: new Response(null, { status: 200 }) })) as never);
  const waits: number[] = [];
  const seen: number[] = [];
  try {
    const last = await untilEnded(job("queued", 0), (j) => seen.push(j.done), async (ms) => void waits.push(ms));
    expect(last.state).toBe("done");
    expect(seen).toEqual([110, 220, 300]);
    expect(waits).toEqual([1000, 1500, 2250]);
    expect(get).toHaveBeenCalledWith("/api/v1/employees/bulk-jobs/{job_id}", { params: { path: { job_id: "job-1" } } });
    // A job that has already ended is not read again.
    expect((await untilEnded(job("done", 300), () => {}, async () => {})).state).toBe("done");
    expect(get).toHaveBeenCalledTimes(3);
  } finally { get.mockRestore(); }
});

// The refused list's file holds everyone the job refused: every page of the server's cursor, at its largest page size.
test("every refused person is read page by page on the server's cursor", async () => {
  const people = Array.from({ length: 1201 }, (_, i) => ({ employee_id: `p${i}`, name: `Person ${i}`, state: "refused", code: "out_of_scope", processed_at: null }));
  const asked: (string | undefined)[] = [];
  const get = vi.spyOn(api, "GET").mockImplementation((async (_path: string, init: { params: { query: { cursor?: string; limit: number } } }) => {
    const { cursor, limit } = init.params.query;
    asked.push(cursor);
    const from = cursor ? people.findIndex((p) => p.employee_id === cursor) + 1 : 0;
    const items = people.slice(from, from + limit);
    return { data: { items, next_cursor: from + limit < people.length ? items.at(-1)!.employee_id : null }, response: new Response(null, { status: 200 }) };
  }) as never);
  try {
    const all = await allRefused("job-1");
    expect(all).toHaveLength(1201);
    expect(all.at(-1)?.name).toBe("Person 1200");
    expect(asked).toEqual([undefined, "p499", "p999"]);
  } finally { get.mockRestore(); }
});

// The file names each refused person the reader may see by employee number and name; those it may not see (or whose
// record is gone) are counted, one line per reason, rather than written as blank rows.
test("the refused list's rows carry the employee number, and people without a shown name are counted by reason", async () => {
  await loadCatalog("en");
  const item = (id: string, code: string, name?: string, employee_number?: string) => ({ employee_id: id, name, employee_number, state: "refused", code, processed_at: null });
  const rows = refusedCsvRows([
    item("a", "exit_case_open", "Kim Minjun", "E-001"),
    item("b", "exit_case_open", "Kim Minjun", "E-002"),
    item("c", "out_of_scope"),
    item("d", "out_of_scope"),
    item("e", "not_found"),
  ], "crud.bulkExit");
  expect(rows).toEqual([
    ["E-001", "Kim Minjun", jobRefusalText("crud.bulkExit", "exit_case_open")],
    ["E-002", "Kim Minjun", jobRefusalText("crud.bulkExit", "exit_case_open")],
    ["", t("crud.bulkJob.csvUnnamed", { count: 2 }), jobRefusalText("crud.bulkExit", "out_of_scope")],
    ["", t("crud.bulkJob.csvUnnamed", { count: 1 }), jobRefusalText("crud.bulkExit", "not_found")],
  ]);
});

// A job still working is the one the line follows, over a newer receipt or one still queued.
test("progress takes priority over a newer receipt or queued work", () => {
  const last = job("done", 300);
  const queued = job("queued", 0);
  const active = job("stopping", 120);
  expect(featuredJob([last, queued, active])).toBe(active);
  expect(featuredJob([last, queued])).toBe(queued);
  expect(featuredJob([last])).toBe(last);
  expect(featuredJob([])).toBeUndefined();
});

// An ended job is never followed again: one that did not reach everyone needs a fresh read and a new decision.
test("a new intent needs a terminal receipt that did not complete every exit", () => {
  expect(incompleteJob(job("done", 300))).toBe(false);
  expect(incompleteJob(job("running", 5))).toBe(false);
  expect(incompleteJob(job("done", 299))).toBe(true);
  expect(incompleteJob(job("cancelled", 0))).toBe(true);
  expect(incompleteJob(job("failed", 299))).toBe(true);
});

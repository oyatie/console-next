// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, vi } from "vitest";
import { api } from "@console/api";
import { untilEnded, type BulkJob } from "./api";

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

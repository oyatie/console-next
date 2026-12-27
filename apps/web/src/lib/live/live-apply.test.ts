// SPDX-License-Identifier: LicenseRef-Proprietary
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { notifyManager, QueryClient, QueryClientProvider, QueryObserver } from "@tanstack/react-query";
import type { StreamOptions } from "@console/api/events";
import { OWN_ECHO_MS } from "../freshness";
import { get, type PathPrefix } from "../query";
import { useCommand } from "../react/command";
import { closeLive, holdLive, liveApplying, liveHeld, openLive, showHeld } from "./live";
import { REVIEW_READS } from "./topics";

let qc: QueryClient;
let options: StreamOptions;
const frame = (event: string, data: unknown) => options.onFrame({ event, data });
beforeEach(() => {
  vi.useFakeTimers();
  qc = new QueryClient();
  openLive(qc, "http://test/api/v1/events", input => {
    options = input;
    return { get: () => ({ state: "live", since: 0, lastEventAt: null, partial: [] }), subscribe: () => () => {}, lastEventId: "", close: () => {}, reconnect: () => {} };
  });
});
afterEach(() => { closeLive(); qc.clear(); vi.useRealTimers(); });

test.each([false, true])("a held refresh stays applying until its refetch settles (failure: %s)", async (failed) => {
  let resolve!: () => void;
  let reject!: (reason: Error) => void;
  const deferred = new Promise<void>((yes, no) => { resolve = yes; reject = no; });
  const refetch = vi.spyOn(qc, "refetchQueries").mockReturnValueOnce(deferred);
  const changed = vi.fn();
  const off = liveApplying.subscribe(changed);
  try {
    const applying = showHeld();
    expect(liveApplying.get()).toBe(true);
    expect(changed).toHaveBeenCalledTimes(1);
    await Promise.resolve();
    expect(liveApplying.get()).toBe(true);
    if (failed) {
      const error = new Error("refresh unavailable");
      reject(error);
      await expect(applying).rejects.toBe(error);
    } else {
      resolve();
      await Promise.resolve();
      // Still applying until the screens have heard the refetch (one notify tick).
      expect(liveApplying.get()).toBe(true);
      await vi.advanceTimersByTimeAsync(0);
      await applying;
    }
    expect(liveApplying.get()).toBe(false);
    expect(changed).toHaveBeenCalledTimes(2);
    expect(refetch).toHaveBeenCalledTimes(1);
  } finally {
    off();
    refetch.mockRestore();
  }
});

test("a second refresh preserves newly held changes while the first refresh is applying", async () => {
  let resolve!: () => void;
  const deferred = new Promise<void>((yes) => { resolve = yes; });
  const unwatch = new QueryObserver(qc, { ...get("/api/v1/employees"), queryFn: async () => ({}) as never }).subscribe(() => {});
  const refetch = vi.spyOn(qc, "refetchQueries").mockReturnValueOnce(deferred);
  const release = holdLive(true);
  try {
    frame("change", { type: "employee", id: "e1" });
    await vi.advanceTimersByTimeAsync(250);
    expect(liveHeld.get()).toBe(1);
    const applying = showHeld();
    expect(liveHeld.get()).toBe(0);
    frame("change", { type: "employee", id: "e2" });
    await vi.advanceTimersByTimeAsync(250);
    await showHeld();
    expect(refetch).toHaveBeenCalledTimes(1);
    expect(liveHeld.get()).toBe(1);
    expect(liveApplying.get()).toBe(true);
    resolve();
    await vi.advanceTimersByTimeAsync(0);
    await applying;
    expect(liveApplying.get()).toBe(false);
    expect(liveHeld.get()).toBe(1);
  } finally {
    closeLive();
    release();
    unwatch();
    refetch.mockRestore();
  }
});

test.each(["employee", "leave", "identifier_correction"])("own-write %s echoes refresh the inbox without increasing a notice hold", async type => {
  const release = holdLive(true);
  const invalidate = vi.spyOn(qc, "invalidateQueries");
  qc.getMutationCache().build(qc, {}).state.status = "pending";
  try {
    frame("change", { type, id: "e1" });
    await vi.advanceTimersByTimeAsync(250);
    expect(liveHeld.get()).toBe(0);
    expect(invalidate).toHaveBeenCalledWith(expect.objectContaining({ refetchType: "active" }));
  } finally { release(); }
});

/** Presses a real command that declares `invalidates`, and waits for its answer. */
function press(invalidates: readonly PathPrefix[], more: { run?: () => Promise<string>; settle?: boolean } = {}) {
  let command!: { mutateAsync: (input: void) => Promise<string> };
  function Probe({ collect }: { collect: (value: typeof command) => void }) {
    collect(useCommand({ run: async () => "done", invalidates, ...more }));
    return null;
  }
  renderToStaticMarkup(createElement(QueryClientProvider, { client: qc }, createElement(Probe, { collect: (value) => { command = value; } })));
  return command.mutateAsync();
}
const INBOX = "/api/v1/me/action-inbox";
// What was pressed, the change that arrives within the echo window, and whether it is offered as somebody else's.
test.each([
  ["a grant notice", ["/api/v1/access/me", INBOX], "identifier_correction", 1],
  ["a grant notice", ["/api/v1/access/me", INBOX], "leave", 1],
  ["a grant notice", ["/api/v1/access/me", INBOX], "employee", 1],
  ["a grant notice", ["/api/v1/access/me", INBOX], "inbox", 0],
  ["a download", [], "inbox", 1],
  ["a number correction", ["/api/v1/entity-identifier-corrections", INBOX], "identifier_correction", 0],
  ["a leave decision", ["/api/v1/approvals", INBOX], "leave", 0],
  ["a second person's review", REVIEW_READS, "identifier_correction", 0],
  ["a second person's review", REVIEW_READS, "period_lock", 0],
  ["one person's record", ["/api/v1/employees/{id}/rrn"], "employee", 0],
  ["starting the setup over", ["/api/v1"], "identifier_correction", 0],
] as const)("after pressing %s, which changes %j, a change of %s is held as %i new", async (_press, invalidates, type, news) => {
  const read = vi.fn(async () => ({ items: [] }) as never);
  const off = new QueryObserver(qc, { ...get(INBOX, { params: { query: {} } }), queryFn: read }).subscribe(() => {});
  await vi.advanceTimersByTimeAsync(0);
  const release = holdLive(true);
  try {
    await press(invalidates);
    read.mockClear();
    frame("change", { type, id: "x1" });
    await vi.advanceTimersByTimeAsync(250);
    expect(liveHeld.get()).toBe(news);
    expect(read).toHaveBeenCalledTimes(news ? 0 : 1);
  } finally {
    closeLive();
    release();
    off();
  }
});

test("a command that waited for a passkey past the echo window still knows its own change while it settles", async () => {
  let reads = 0;
  const again = Promise.withResolvers<never>();
  const off = new QueryObserver(qc, { ...get(INBOX, { params: { query: {} } }), queryFn: async () => (reads++ ? again.promise : ({ items: [] } as never)) }).subscribe(() => {});
  await vi.advanceTimersByTimeAsync(0);
  const release = holdLive(true);
  try {
    const done = press(REVIEW_READS, { run: () => new Promise((yes) => setTimeout(() => yes("done"), OWN_ECHO_MS + 1_000)), settle: true });
    await vi.advanceTimersByTimeAsync(OWN_ECHO_MS + 1_000);
    expect(reads).toBe(2);
    frame("change", { type: "period_lock", id: null });
    await vi.advanceTimersByTimeAsync(250);
    expect(liveHeld.get()).toBe(0);
    again.resolve({ items: [] } as never);
    await expect(done).resolves.toBe("done");
  } finally {
    closeLive();
    release();
    off();
  }
});

test("the held refresh stays applying until the shown reads have published their new data", async () => {
  const inbox = get("/api/v1/me/action-inbox", { params: { query: {} } });
  let items = ["undated"];
  const observer = new QueryObserver(qc, { ...inbox, queryFn: async () => ({ items }) as never });
  // A screen hears its observer through notifyManager.batchCalls (as useQuery subscribes), a task after the cache took it.
  const published: unknown[] = [];
  const off = observer.subscribe(notifyManager.batchCalls((r: { data: unknown }) => published.push(r.data)));
  await vi.advanceTimersByTimeAsync(0);
  const release = holdLive(true);
  let paintedWhenApplied: unknown;
  const offApplying = liveApplying.subscribe(() => { if (!liveApplying.get()) paintedWhenApplied = published.at(-1); });
  try {
    items = ["dated", "undated"];
    frame("change", { type: "employee", id: "e1" });
    await vi.advanceTimersByTimeAsync(250);
    const applying = showHeld();
    await vi.advanceTimersByTimeAsync(0);
    await applying;
    expect(liveApplying.get()).toBe(false);
    // Clearing first would remount the list from the old pages, then insert the new group a task later.
    expect(paintedWhenApplied).toEqual({ items: ["dated", "undated"] });
  } finally {
    offApplying();
    off();
    release();
  }
});

test("a stream gap on a held dashboard refetches current appearance and preserves the dashboard snapshot", async () => {
  const release = holdLive(true);
  const workspace = vi.fn(async () => ({ layout: {} }));
  const employee = vi.fn(async () => ({} as never));
  const unwatchWorkspace = new QueryObserver(qc, { ...get("/api/v1/me/workspace"), queryFn: workspace }).subscribe(() => {});
  const unwatchEmployee = new QueryObserver(qc, { ...get("/api/v1/employees"), queryFn: employee }).subscribe(() => {});
  try {
    await vi.advanceTimersByTimeAsync(0);
    workspace.mockClear();
    employee.mockClear();
    frame("reset", { reason: "gap" });
    await vi.advanceTimersByTimeAsync(11_000);
    expect(workspace).toHaveBeenCalledOnce();
    expect(employee).not.toHaveBeenCalled();
    expect(liveHeld.get()).toBe(1);
  } finally {
    unwatchWorkspace();
    unwatchEmployee();
    release();
  }
});

test.each(["reset", "change"] as const)("a held view refreshes module access on a tenant policy %s", async event => {
  const release = holdLive(true);
  const grants = vi.fn(async () => ({ capabilities: [] }));
  const stop = new QueryObserver(qc, { ...get("/api/v1/me/authz"), queryFn: grants }).subscribe(() => {});
  try {
    await vi.advanceTimersByTimeAsync(0);
    grants.mockClear();
    frame(event, event === "reset" ? { reason: "gap" } : { type: "tenant_settings" });
    await vi.advanceTimersByTimeAsync(11_000);
    expect(grants).toHaveBeenCalledOnce();
  } finally {
    stop();
    release();
  }
});

test("a tenant policy change re-reads the effective access the main menu is drawn from, even on a held view", async () => {
  const release = holdLive(true);
  const access = vi.fn(async () => ({ entries: [] }));
  const stop = new QueryObserver(qc, { ...get("/api/v1/access/me"), queryFn: access }).subscribe(() => {});
  try {
    await vi.advanceTimersByTimeAsync(0);
    access.mockClear();
    frame("change", { type: "tenant_settings" });
    await vi.advanceTimersByTimeAsync(0);
    expect(access).toHaveBeenCalledOnce();
    expect(liveHeld.get()).toBe(0);
  } finally {
    stop();
    release();
  }
});

test.each(["user", "role"])("a held form refreshes grants once for a burst of %s changes and holds its other reads", async topic => {
  const release = holdLive(true);
  const grants = vi.fn(async () => ({ capabilities: [] }));
  const staff = vi.fn(async () => []);
  const stopGrants = new QueryObserver(qc, { ...get("/api/v1/me/authz"), queryFn: grants }).subscribe(() => {});
  const stopStaff = new QueryObserver(qc, { ...get("/api/v1/users"), queryFn: staff }).subscribe(() => {});
  try {
    await vi.advanceTimersByTimeAsync(0);
    grants.mockClear();
    staff.mockClear();
    frame("change", { type: topic });
    frame("change", { type: topic });
    await vi.advanceTimersByTimeAsync(11_000);
    expect(grants).toHaveBeenCalledOnce();
    expect(staff).not.toHaveBeenCalled();
  } finally { stopStaff(); stopGrants(); release(); }
});

test("a bulk job's batches are read during this tab's own-write window, with the people they changed", async () => {
  const job = get("/api/v1/employees/bulk-jobs/{job_id}", { params: { path: { job_id: "j1" } } });
  let state = "queued";
  const observer = new QueryObserver(qc, { ...job, queryFn: async () => ({ state }) as never });
  const off = observer.subscribe(() => undefined);
  const roster = vi.fn(async () => ({}) as never);
  const person = get("/api/v1/employees/{id}", { params: { path: { id: "e1" } } });
  const rows = new QueryObserver(qc, { ...person, queryFn: roster }).subscribe(() => undefined);
  await vi.advanceTimersByTimeAsync(0);
  roster.mockClear();
  await qc.getMutationCache().build(qc, { mutationFn: async () => 1 }).execute(undefined);
  state = "done";
  frame("change", { type: "bulk_job", id: "j1" });
  await vi.advanceTimersByTimeAsync(250);
  expect(observer.getCurrentResult().data).toEqual({ state: "done" });
  expect(roster).toHaveBeenCalledTimes(1);
  off();
  rows();
});

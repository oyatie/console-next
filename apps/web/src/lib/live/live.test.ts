import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { interactionHeaders, lastTouch, session } from "@console/api";
import type { StreamOptions, StreamSnapshot, StreamState } from "@console/api/events";
import { get, isInvalidated } from "../query";
import { closeLive, holdLive, liveApplying, liveHeld, liveStatus, onRecordChange, openLive, reconnectLive, showHeld } from "./live";

// A fake stream the test drives: frames, state flips and the cursor.
const fake = vi.hoisted(() => ({ opts: null as StreamOptions | null, snap: null as StreamSnapshot | null, lastEventId: "", listeners: new Set<() => void>(), closed: 0, reconnected: 0 }));
vi.mock("@console/api/events", () => ({
  openEventStream: (o: StreamOptions) => {
    fake.opts = o;
    fake.snap = { state: "connecting", since: Date.now(), lastEventAt: null, partial: [] };
    fake.lastEventId = "";
    fake.listeners.clear();
    return {
      get: () => fake.snap,
      subscribe: (l: () => void) => (fake.listeners.add(l), () => void fake.listeners.delete(l)),
      get lastEventId() {
        return fake.lastEventId;
      },
      close: () => void fake.closed++,
      reconnect: () => void fake.reconnected++,
    };
  },
}));
const to = (state: StreamState) => {
  fake.snap = { ...fake.snap!, state, since: Date.now() };
  fake.listeners.forEach((l) => l());
};
const frame = (event: string, data: unknown) => fake.opts!.onFrame({ event, data });

const E1 = get("/api/v1/employees/{id}", { params: { path: { id: "e1" } } });
const E2 = get("/api/v1/employees/{id}", { params: { path: { id: "e2" } } });
const LIST = get("/api/v1/employees", { params: { query: {} } });
const CHANGES = get("/api/v1/org-changes", { params: { query: {} } });
let qc: QueryClient;
const load = async (...qs: object[]) => {
  for (const q of qs) await qc.prefetchQuery({ ...(q as typeof E1), queryFn: async () => ({}) as never });
};
const stale = () => [E1, E2, LIST, CHANGES].map((q) => isInvalidated(qc, q));

beforeEach(async () => {
  vi.useFakeTimers();
  qc = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity, gcTime: Infinity } } });
  await load(E1, E2, LIST, CHANGES);
  openLive(qc, "http://test/api/v1/events");
});
afterEach(() => {
  closeLive();
  session.set(null);
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

test("document publication interrupts consent immediately even while changes are held or a write is pending", () => {
  session.set({ access_token: "token", token_type: "Bearer", refresh_expires_at: "2027-01-01T00:00:00Z", requires_passkey_setup: false, privacy_consent_accepted: true });
  const release = holdLive(true);
  qc.getMutationCache().build(qc, {}).state.status = "pending";
  try {
    frame("privacy_consent", { accepted: false });
    expect(session.consentAccepted).toBe(false);
    expect(stale()).toEqual([false, false, false, false]);
  } finally { release(); }
});

test("a refused reconnect uses the shared consent handler without reporting input", async () => {
  session.set({ access_token: "token", token_type: "Bearer", refresh_expires_at: "2027-01-01T00:00:00Z", requires_passkey_setup: false, privacy_consent_accepted: true });
  const send = vi.fn(async (_input: string, _init: RequestInit) => new Response(JSON.stringify({ error: { code: "privacy_consent_required", message: "Review documents" } }), { status: 403 }));
  vi.stubGlobal("fetch", send);
  const response = await fake.opts!.fetch!("http://test/api/v1/events", { headers: { authorization: "Bearer token" }, signal: new AbortController().signal });
  expect(response.status).toBe(403);
  expect(session.consentAccepted).toBe(false);
  expect(send).toHaveBeenCalledTimes(1);
  expect(send.mock.calls[0]![1].headers).not.toHaveProperty("x-last-interaction");
});

test("a change frame invalidates its record and lists after the debounce, nothing else", async () => {
  frame("change", { type: "employee", id: "e1", at: "2026-10-06T09:00:00Z" });
  expect(stale()).toEqual([false, false, false, false]);
  await vi.advanceTimersByTimeAsync(250);
  expect(stale()).toEqual([true, false, true, false]);
});

test("a burst of frames lands as one invalidation", async () => {
  const spy = vi.spyOn(qc, "invalidateQueries");
  frame("change", { type: "employee", id: "e1" });
  frame("change", { type: "employee", id: "e2" });
  frame("change", { type: "org_change", id: "c1" });
  await vi.advanceTimersByTimeAsync(250);
  expect(spy).toHaveBeenCalledTimes(1);
  expect(stale()).toEqual([true, true, true, true]);
});

test("a reconnect that lost its cursor re-reads everything exactly once; a resumed one, partial updates and blips do not", async () => {
  const spy = vi.spyOn(qc, "invalidateQueries");
  to("live"); // first connection: nothing to catch up on
  to("connecting");
  to("live"); // no cursor was sent: lost
  fake.snap = { ...fake.snap!, partial: ["employee"] };
  fake.listeners.forEach((l) => l()); // a hello's partial list, still live
  await vi.advanceTimersByTimeAsync(250);
  expect(spy).toHaveBeenCalledTimes(1);
  expect(stale()).toEqual([true, true, true, true]);
  fake.lastEventId = "42";
  to("connecting");
  to("live"); // resumed with Last-Event-ID: the server replays
  await vi.advanceTimersByTimeAsync(10_000);
  expect(spy).toHaveBeenCalledTimes(1);
});

test("nothing re-reads on a timer: an hour of a live, quiet stream invalidates nothing", async () => {
  const spy = vi.spyOn(qc, "invalidateQueries");
  to("live");
  await vi.advanceTimersByTimeAsync(3_600_000);
  expect(spy).not.toHaveBeenCalled();
});

test("reset re-reads everything once, within the jitter window", async () => {
  vi.spyOn(Math, "random").mockReturnValue(0.5);
  frame("reset", { reason: "pruned" });
  await vi.advanceTimersByTimeAsync(5_000);
  expect(stale()).toEqual([false, false, false, false]);
  await vi.advanceTimersByTimeAsync(250);
  expect(stale()).toEqual([true, true, true, true]);
});

test("a record on screen changed elsewhere is announced; an unshown one, or this tab's own write, is not", async () => {
  const seen: string[] = [];
  const off = onRecordChange((c) => seen.push(c.id));
  const shown = new QueryObserver(qc, E1).subscribe(() => undefined);
  frame("change", { type: "employee", id: "e2" });
  frame("change", { type: "employee", id: "e1", at: "2026-10-06T09:00:00Z" });
  expect(seen).toEqual(["e1"]);
  await qc.getMutationCache().build(qc, { mutationFn: async () => 1 }).execute(undefined);
  frame("change", { type: "employee", id: "e1" });
  expect(seen).toEqual(["e1"]);
  shown();
  off();
});

test("an import job's completion is read during this tab's own-write window", async () => {
  const query = get("/api/v1/employees/import/{run_id}/apply", { params: { path: { run_id: "r1" } } });
  let state = "applying";
  const observer = new QueryObserver(qc, { ...query, queryFn: async () => ({ state }) as never });
  const off = observer.subscribe(() => undefined);
  await vi.advanceTimersByTimeAsync(0);
  expect(observer.getCurrentResult().data).toEqual({ state: "applying" });
  await qc.getMutationCache().build(qc, { mutationFn: async () => 1 }).execute(undefined);
  state = "done";
  frame("change", { type: "import_run", id: "r1" });
  await vi.advanceTimersByTimeAsync(250);
  expect(observer.getCurrentResult().data).toEqual({ state: "done" });
  off();
});

test("this tab's own write's echo re-reads and marks nothing (the sheet's reads stay as opened); another's change re-reads", async () => {
  const read = vi.fn(async () => ({}) as never);
  const off = new QueryObserver(qc, { ...E1, queryFn: read }).subscribe(() => undefined);
  await vi.advanceTimersByTimeAsync(0);
  read.mockClear();
  await qc.getMutationCache().build(qc, { mutationFn: async () => 1 }).execute(undefined);
  frame("change", { type: "employee", id: "e1" });
  await vi.advanceTimersByTimeAsync(250);
  expect(read).not.toHaveBeenCalled();
  expect(stale()).toEqual([false, false, false, false]);
  await vi.advanceTimersByTimeAsync(5_000); // past the echo window: someone else's change
  frame("change", { type: "employee", id: "e1" });
  await vi.advanceTimersByTimeAsync(250);
  expect(read).toHaveBeenCalledTimes(1);
  off();
});

test("while a sheet is open a change from elsewhere waits: marked stale, re-read when the last sheet closes", async () => {
  const read = vi.fn(async () => ({}) as never);
  const off = new QueryObserver(qc, { ...E1, queryFn: read }).subscribe(() => undefined);
  await vi.advanceTimersByTimeAsync(0);
  read.mockClear();
  const [a, b] = [holdLive(), holdLive()];
  frame("change", { type: "employee", id: "e1" });
  await vi.advanceTimersByTimeAsync(250);
  expect(read).not.toHaveBeenCalled();
  expect(isInvalidated(qc, E1)).toBe(true);
  expect(liveHeld.get()).toBe(0); // a sheet shows no held notice
  a();
  await vi.advanceTimersByTimeAsync(0);
  expect(read).not.toHaveBeenCalled(); // one sheet still open
  b();
  await vi.advanceTimersByTimeAsync(0);
  expect(read).toHaveBeenCalledTimes(1);
  off();
});

test("a dashboard holds changes from elsewhere behind its notice until pressed; nothing moves meanwhile", async () => {
  const read = vi.fn(async () => ({}) as never);
  const off = new QueryObserver(qc, { ...E1, queryFn: read }).subscribe(() => undefined);
  await vi.advanceTimersByTimeAsync(0);
  read.mockClear();
  const release = holdLive(true);
  const sheet = holdLive();
  frame("change", { type: "employee", id: "e1" });
  await vi.advanceTimersByTimeAsync(250);
  frame("change", { type: "org_change", id: "c1" });
  await vi.advanceTimersByTimeAsync(250);
  expect(liveHeld.get()).toBe(1); // nothing shown here reads the org change
  sheet(); // a sheet closing on a dashboard applies nothing
  await vi.advanceTimersByTimeAsync(0);
  expect(read).not.toHaveBeenCalled();
  showHeld();
  await vi.advanceTimersByTimeAsync(0);
  expect(read).toHaveBeenCalledTimes(1);
  expect(liveHeld.get()).toBe(0);
  release();
  off();
});

test("the stream is never user activity: frames, re-reads and reconnects record no input (BW-24 / INF-03)", async () => {
  to("live");
  frame("change", { type: "employee", id: "e1", ver: null, at: "2026-10-08T00:00:00Z" });
  frame("reset", { reason: "gap" });
  to("connecting");
  to("live");
  await vi.advanceTimersByTimeAsync(3_600_000);
  expect(lastTouch()).toBeNull();
  expect(interactionHeaders()).toEqual({});
});

test("the shell sees the stream state, and closing leaves it offline", () => {
  to("live"); expect(liveStatus.get().state).toBe("live");
  reconnectLive(); closeLive();
  expect(liveStatus.get()).toMatchObject({ state: "offline", lastEventAt: null });
  expect(fake.reconnected).toBeGreaterThan(0); expect(fake.closed).toBeGreaterThan(0);
});
test.each(["ops_recovery", "tenant_erase"])("a customer's %s step by somebody else survives this tab's recent-write window", async (type) => {
  const query = get("/api/platform/orgs/{id}/ops-recovery", { params: { path: { id: "o1" } } });
  await load(query);
  await qc.getMutationCache().build(qc, { mutationFn: async () => 1 }).execute(undefined);
  frame("change", { type, id: "r1" });
  await vi.advanceTimersByTimeAsync(250);
  expect(isInvalidated(qc, query)).toBe(true);
});

test("a dated inbox insert waits behind the dashboard notice without moving the painted rows", async () => {
  const inbox = get("/api/v1/me/action-inbox", { params: { query: {} } });
  const undated = { id: "undated", due: null };
  const dated = { id: "dated", due: "2026-10-26T00:00:00Z" };
  let items = [undated] as (typeof undated | typeof dated)[];
  const read = vi.fn(async () => ({ items }) as never);
  const observer = new QueryObserver(qc, { ...inbox, queryFn: read });
  const off = observer.subscribe(() => {});
  await vi.advanceTimersByTimeAsync(0);
  expect(read).toHaveBeenCalledTimes(1);
  const release = holdLive(true);
  try {
    items = [dated, undated];
    frame("change", { type: "employee", id: "e1" });
    await vi.advanceTimersByTimeAsync(250);
    expect(read).toHaveBeenCalledTimes(1);
    expect(observer.getCurrentResult().data).toEqual({ items: [undated] });
    expect(isInvalidated(qc, inbox)).toBe(true);
    expect(liveHeld.get()).toBe(1);
    const applying = showHeld();
    expect(liveApplying.get()).toBe(true);
    await vi.advanceTimersByTimeAsync(0);
    await applying;
    expect(read).toHaveBeenCalledTimes(2);
    expect(observer.getCurrentResult().data).toEqual({ items: [dated, undated] });
    expect(liveHeld.get()).toBe(0);
    expect(liveApplying.get()).toBe(false);
  } finally {
    off();
    release();
  }
});

test("an own write refreshes the inbox while record snapshots keep their echo hold", async () => {
  const inbox = get("/api/v1/me/action-inbox", { params: { query: {} } });
  let reads = 0;
  const off = new QueryObserver(qc, { ...inbox, queryFn: async () => { reads++; return {} as never; } }).subscribe(() => {});
  await vi.advanceTimersByTimeAsync(0);
  const before = reads;
  await qc.getMutationCache().build(qc, { mutationFn: async () => 1 }).execute(undefined);
  frame("change", { type: "employee", id: "e1" });
  await vi.advanceTimersByTimeAsync(250);
  expect(reads).toBe(before + 1);
  expect(stale()).toEqual([false, false, false, false]);
  off();
});

test.each([["identifier_correction", "/api/v1/entity-identifier-corrections/{id}"], ["leave", "/api/v1/approvals/{id}"]] as const)("another person's %s decision survives this tab's recent-write window", async (type, path) => {
  const mine = get("/api/v1/me/action-inbox");
  const detail = get(path, { params: { path: { id: "case" } } });
  await load(mine, detail);
  await qc.getMutationCache().build(qc, { mutationFn: async () => 1 }).execute(undefined);
  frame("change", { type, id: "case" });
  await vi.advanceTimersByTimeAsync(250);
  expect(isInvalidated(qc, mine)).toBe(true);
  expect(isInvalidated(qc, detail)).toBe(true);
});

test("an org decision refreshes the request and list during the drafter's recent-write window without an echo notice", async () => {
  let status = "IN_APPROVAL";
  const query = get("/api/v1/org-changes", { params: { query: { limit: 1 } } });
  const detail = get("/api/v1/org-changes/{id}", { params: { path: { id: "c1" } } });
  const read = async () => ({ status }) as never;
  const list = new QueryObserver(qc, { ...query, queryFn: read });
  const record = new QueryObserver(qc, { ...detail, queryFn: read });
  const notice = vi.fn();
  const off = [list.subscribe(() => {}), record.subscribe(() => {}), onRecordChange(notice)];
  try {
    await vi.advanceTimersByTimeAsync(0);
    expect(list.getCurrentResult().data).toEqual({ status: "IN_APPROVAL" });
    await qc.getMutationCache().build(qc, { mutationFn: async () => 1 }).execute(undefined);
    status = "REJECTED";
    frame("change", { type: "org_change", id: "c1" });
    await vi.advanceTimersByTimeAsync(250);
    expect(list.getCurrentResult().data).toEqual({ status: "REJECTED" });
    expect(record.getCurrentResult().data).toEqual({ status: "REJECTED" });
    expect(notice).not.toHaveBeenCalled();
  } finally { off.forEach(unsubscribe => unsubscribe()); }
});

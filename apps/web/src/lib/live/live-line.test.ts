// SPDX-License-Identifier: LicenseRef-Proprietary
import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError } from "@console/api";
import type { StreamSnapshot, StreamState } from "@console/api/events";
import { get, invalidateWhere } from "../query";
import { closeLive, holdLive, openLive, retryLive } from "./live";

const E1 = get("/api/v1/employees/{id}", { params: { path: { id: "e1" } } });
beforeEach(() => { vi.useFakeTimers(); });
afterEach(() => { closeLive(); vi.unstubAllGlobals(); vi.useRealTimers(); });

test("a read without an answer asks for the line, and what failed without it is read again once it is back", async () => {
  let away = false;
  const line = vi.fn();
  vi.stubGlobal("consoleChunkGuard", { away: () => away, line });
  const heard = new EventTarget();
  vi.stubGlobal("addEventListener", heard.addEventListener.bind(heard));
  vi.stubGlobal("removeEventListener", heard.removeEventListener.bind(heard));
  const tell = (now: boolean) => { away = now; heard.dispatchEvent(new Event("console:line")); };
  let snap: StreamSnapshot = { state: "connecting", since: 0, lastEventAt: null, partial: [] };
  const listeners = new Set<() => void>();
  const to = (state: StreamState) => { snap = { ...snap, state }; listeners.forEach((l) => l()); };
  const qc = new QueryClient();
  openLive(qc, "http://test/api/v1/events", () => ({
    get: () => snap, subscribe: (l) => (listeners.add(l), () => void listeners.delete(l)), lastEventId: "", close: () => {}, reconnect: () => {},
  }));
  let answer = async (): Promise<never> => { throw new ApiError(503, "service_unavailable", ""); };
  const read = new QueryObserver(qc, { ...E1, retry: false, staleTime: 0, queryFn: () => answer() });
  const off = read.subscribe(() => {});
  try {
    await vi.advanceTimersByTimeAsync(0);
    expect(line).not.toHaveBeenCalled(); // the server refused: there is a line
    answer = async () => { throw new TypeError("Failed to fetch"); };
    await read.refetch();
    expect(line).toHaveBeenCalled();
    tell(true);
    answer = async () => ({ name: "back" }) as never;
    await vi.advanceTimersByTimeAsync(0);
    expect(read.getCurrentResult().isError).toBe(true);
    tell(false);
    await vi.advanceTimersByTimeAsync(0);
    expect(read.getCurrentResult().data).toEqual({ name: "back" });
    line.mockClear();
    to("live");
    to("connecting"); // the stream notices a dead network before any click does
    expect(line).toHaveBeenCalledOnce();
  } finally { off(); }
});

test("a line that is back leaves what an open form holds back unread, so that its save still meets the other person's change", async () => {
  vi.stubGlobal("consoleChunkGuard", { away: () => false, line: () => {} });
  const qc = new QueryClient();
  openLive(qc, "http://test/api/v1/events", () => ({
    get: () => ({ state: "live", since: 0, lastEventAt: null, partial: [] }), subscribe: () => () => {}, lastEventId: "", close: () => {}, reconnect: () => {},
  }));
  const queryFn = vi.fn(async () => ({}) as never);
  const off = new QueryObserver(qc, { ...E1, queryFn }).subscribe(() => {});
  const release = holdLive();
  try {
    await vi.advanceTimersByTimeAsync(0);
    await invalidateWhere(qc, () => true, false);
    await retryLive();
    expect(queryFn).toHaveBeenCalledTimes(1);
  } finally { release(); off(); }
});

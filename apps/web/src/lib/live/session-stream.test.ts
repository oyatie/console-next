// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, expect, test, vi } from "vitest";
import { QueryClient } from "@tanstack/react-query";
import { chunk, crashed } from "../chunk-guard";
import { fetchLive, sessionStream, streamReady } from "./session-stream";

const fetched = vi.hoisted(() => ({ openLive: vi.fn(), closeLive: vi.fn() }));
vi.mock("./live", () => fetched);
vi.mock("../chunk-guard", () => ({ chunk: vi.fn(), crashed: vi.fn() }));
afterEach(() => { sessionStream(new QueryClient())(false); vi.clearAllMocks(); });

function setup() {
  const openLive = vi.fn();
  const closeLive = vi.fn();
  const ready = Promise.withResolvers<typeof import("./live")>();
  vi.mocked(chunk).mockReturnValue(ready.promise);
  const qc = new QueryClient();
  return { setActive: sessionStream(qc), ready, openLive, closeLive, qc,
    loaded: async () => { ready.resolve({ openLive, closeLive } as unknown as typeof import("./live")); await ready.promise; } };
}

test("signed-out sessions do not load the event client", () => {
  const { setActive } = setup();
  setActive(false);
  expect(chunk).not.toHaveBeenCalled();
});

test("an active session opens once loaded and closes synchronously on sign-out", async () => {
  const { setActive, loaded, openLive, closeLive, qc } = setup();
  setActive(true);
  expect(openLive).not.toHaveBeenCalled();
  await loaded();
  expect(openLive).toHaveBeenCalledExactlyOnceWith(qc);
  setActive(false);
  expect(closeLive).toHaveBeenCalledOnce();
  setActive(true);
  expect(openLive).toHaveBeenCalledTimes(2);
});

test("sign-out while loading never opens a stale stream", async () => {
  const { setActive, loaded, openLive } = setup();
  setActive(true);
  setActive(false);
  await loaded();
  expect(openLive).not.toHaveBeenCalled();
});

test("a replacement session opens only the latest pending stream", async () => {
  const { setActive, loaded, openLive, qc } = setup();
  setActive(true);
  setActive(false);
  setActive(true);
  await loaded();
  expect(openLive).toHaveBeenCalledExactlyOnceWith(qc);
});

test("an unrecoverable event chunk failure reaches the static crash screen", async () => {
  const { setActive, ready } = setup();
  setActive(true);
  const error = new Error("load failed");
  ready.reject(error);
  await ready.promise.catch(() => {});
  await vi.waitFor(() => expect(crashed).toHaveBeenCalledOnce());
});

test("readiness waits until the active stream opens", async () => {
  const { setActive, loaded, openLive } = setup();
  setActive(true);
  const read = vi.fn();
  const loading = streamReady().then(read);
  await Promise.resolve();
  expect(read).not.toHaveBeenCalled();
  await loaded();
  await loading;
  expect(openLive).toHaveBeenCalledBefore(read);
  setActive(true);
  await streamReady();
  expect(openLive).toHaveBeenCalledTimes(2);
});

test("inactive readiness does not wait for a superseded chunk", async () => {
  const { setActive, loaded, openLive } = setup();
  await streamReady();
  setActive(true);
  setActive(false);
  await streamReady();
  await loaded();
  expect(openLive).not.toHaveBeenCalled();
});

test("a waiting loader follows the replacement session's chunk", async () => {
  const first = setup();
  first.setActive(true);
  const read = vi.fn();
  const loading = streamReady().then(read);
  first.setActive(false);
  const second = setup();
  first.setActive(true);
  await first.loaded();
  await Promise.resolve();
  expect(read).not.toHaveBeenCalled();
  expect(first.openLive).not.toHaveBeenCalled();
  await second.loaded();
  await loading;
  expect(second.openLive).toHaveBeenCalledBefore(read);
});

test("a failed stream chunk holds loaders behind the static recovery screen", async () => {
  const { setActive, ready } = setup();
  setActive(true);
  const read = vi.fn();
  void streamReady().then(read, read);
  ready.reject(new Error("load failed"));
  await vi.waitFor(() => expect(crashed).toHaveBeenCalledOnce());
  expect(read).not.toHaveBeenCalled();
});

test("readiness subscribers see pending, superseded and opened revisions", async () => {
  const { setActive, loaded } = setup();
  const snapshots: boolean[] = [];
  const off = streamReady.subscribe(() => snapshots.push(streamReady.get()));
  try {
    expect(streamReady.get()).toBe(true);
    setActive(true);
    expect(streamReady.get()).toBe(false);
    setActive(false);
    expect(streamReady.get()).toBe(true);
    setActive(true);
    await loaded();
    expect(streamReady.get()).toBe(true);
    expect(snapshots).toEqual([false, true, false, true]);
  } finally { off(); }
});

test("failed readiness stays closed and notifies no successful revision", async () => {
  const { setActive, ready } = setup();
  const changed = vi.fn();
  const off = streamReady.subscribe(changed);
  try {
    setActive(true);
    ready.reject(new Error("load failed"));
    await vi.waitFor(() => expect(crashed).toHaveBeenCalledOnce());
    expect(streamReady.get()).toBe(false);
    expect(changed).toHaveBeenCalledOnce();
    expect(crashed).toHaveBeenCalledOnce();
  } finally { off(); }
});

// Last: this page has the event client from here on.
test("an event client fetched with the page opens in the moment the session is back", async () => {
  await fetchLive();
  const { setActive, qc } = setup();
  setActive(true);
  expect(fetched.openLive).toHaveBeenCalledExactlyOnceWith(qc);
  expect(streamReady.get()).toBe(true);
  expect(chunk).not.toHaveBeenCalled();
  setActive(false);
  expect(fetched.closeLive).toHaveBeenCalledOnce();
});

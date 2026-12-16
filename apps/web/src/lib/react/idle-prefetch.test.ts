// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, vi } from "vitest";
import { idlePrefetch, scheduleIdle } from "./idle-prefetch";

test("a list reads ahead while idle until its cap, never on top of a read, a settling list or past its end", () => {
  const ready = { loaded: 100, hasNext: true, fetching: false, settling: false };
  expect(idlePrefetch(ready, 2000)).toBe(true);
  expect(idlePrefetch({ ...ready, loaded: 1900 }, 2000)).toBe(true);
  expect(idlePrefetch({ ...ready, loaded: 2000 }, 2000)).toBe(false);
  expect(idlePrefetch({ ...ready, fetching: true }, 2000)).toBe(false);
  expect(idlePrefetch({ ...ready, settling: true }, 2000)).toBe(false);
  expect(idlePrefetch({ ...ready, hasNext: false }, 2000)).toBe(false);
});

test("an idle read-ahead waits for an idle moment and is dropped when the list moves on", () => {
  vi.useFakeTimers();
  try {
    const run = vi.fn();
    scheduleIdle(run);
    expect(run).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1000);
    expect(run).toHaveBeenCalledTimes(1);
    const dropped = vi.fn();
    const cancel = scheduleIdle(dropped);
    cancel();
    vi.advanceTimersByTime(1000);
    expect(dropped).not.toHaveBeenCalled();
  } finally {
    vi.useRealTimers();
  }
});

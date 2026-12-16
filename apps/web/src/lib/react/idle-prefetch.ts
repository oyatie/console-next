// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { cancelRead } from "../query";

/** Whether an idle moment reads a list's next page: more to read, no read in flight or settling, and under `cap` rows. */
export const idlePrefetch = (s: { loaded: number; hasNext: boolean; fetching: boolean; settling: boolean }, cap: number) =>
  s.hasNext && !s.fetching && !s.settling && s.loaded < cap;

/** Runs `run` in the browser's next idle moment (a short timer where there is no idle callback); returns its cancel. */
export function scheduleIdle(run: () => void): () => void {
  if (typeof requestIdleCallback === "function") {
    const id = requestIdleCallback(run);
    return () => cancelIdleCallback(id);
  }
  const id = setTimeout(run, 200);
  return () => clearTimeout(id);
}

/**
 * Reads an infinite list ahead one page per idle moment, up to `cap` rows (idlePrefetch). Every loaded page is re-read
 * when a command invalidates the list, so the cap also bounds that cost. A read ahead still in flight when the list is
 * held (`holding`: rows picked) is cancelled, so its rows never land under that press. Returns whether its own read is
 * in flight: a "loading more" sign is for a reader who reached the end, not for a read ahead.
 */
export function useIdlePrefetch(
  list: { hasNextPage: boolean; isFetching: boolean; fetchNextPage: () => Promise<unknown> },
  listRead: Parameters<typeof cancelRead>[1],
  { loaded, cap, settling, holding }: { loaded: number; cap: number; settling: boolean; holding: boolean },
) {
  const client = useQueryClient();
  const [ahead, setAhead] = useState(false);
  const go = idlePrefetch({ loaded, hasNext: list.hasNextPage, fetching: list.isFetching, settling: settling || holding }, cap);
  const { fetchNextPage } = list;
  useEffect(() => (go ? scheduleIdle(() => {
    setAhead(true);
    void fetchNextPage().finally(() => setAhead(false));
  }) : undefined), [go, fetchNextPage]);
  // Only a hold cancels: a filter change has a new key, whose first read must never be cancelled here.
  const cancelAhead = holding && ahead;
  useEffect(() => {
    if (cancelAhead) void cancelRead(client, listRead);
  }, [cancelAhead, client, listRead]);
  return ahead;
}

import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { freshOnOpen, isInvalidated, readIdentity } from "../query";

/**
 * A read that a command invalidated since it was cached is shown only once re-read on arrival: drawn from the old
 * cache, the screen can flip (an empty state turning into a chart) under a pointer or a form already in use.
 * Decided on arrival at each query key; a later invalidation keeps what is on screen until its re-read lands.
 * With `keepDrawn` (a read stepped between keys under `keepPreviousData`, such as a month), a key reached while the
 * screen shows another keeps that one drawn until the re-read lands, as `keepPreviousData` does for a key never read.
 */
export function useFreshOnArrival<R extends { isFetchedAfterMount: boolean; isError: boolean; isFetching: boolean; data: unknown }>(q: R, read: Parameters<typeof isInvalidated>[1], keepDrawn = false) {
  const qc = useQueryClient();
  const key = readIdentity(read);
  const [arrival, setArrival] = useState(() => ({ key, changed: isInvalidated(qc, read) }));
  const [drawn, setDrawn] = useState<R["data"]>();
  if (arrival.key !== key) {
    setArrival({ key, changed: isInvalidated(qc, read) });
    return q; // React discards this pass and renders again with the decision for `key`.
  }
  const shown = arrival.changed ? freshOnOpen(q) : q;
  if (!keepDrawn) return shown;
  if (shown.data !== undefined) {
    if (shown.data !== drawn) setDrawn(shown.data);
    return shown;
  }
  return drawn === undefined ? shown : { ...shown, data: drawn, isPending: false, isPlaceholderData: true };
}

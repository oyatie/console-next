import { useEffect, useSyncExternalStore } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { isInvalidated } from "../query";
import { holdLive, liveHeld } from "./live";

/**
 * Holds live re-reads while `on` (lib/live `holdLive`): a sheet or dialog while open, so nothing moves under it and
 * its own reads stay as opened; a dashboard (`notice`) while mounted, so another session's change waits for the
 * user's press on the held notice instead of moving rows nobody touched.
 */
export const useLiveHold = (on: boolean, notice = false) => useEffect(() => (on ? holdLive(notice) : undefined), [on, notice]);

/**
 * Whether a held change marked one of `reads` stale: a record page offers its notice for those only, since a held
 * frame may name something else on the page. The held count re-renders as changes land, after their reads are marked.
 */
export function useHeldFor(reads: readonly Parameters<typeof isInvalidated>[1][]) {
  const qc = useQueryClient();
  const held = useSyncExternalStore(liveHeld.subscribe, liveHeld.get, liveHeld.get);
  return held > 0 && reads.some((read) => isInvalidated(qc, read));
}

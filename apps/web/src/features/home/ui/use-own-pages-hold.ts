// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState } from "react";
import { PAGE_HOLD_MS } from "../../../lib/freshness";
import { useEmployeeLink } from "../../../reference/person/ui/use-employee-link";
import type { AttentionInboxResponse } from "../domain/inbox-filter";

/**
 * Whether the page waits for the account of somebody who handles nobody else's work: their own pages (`NoWork`) stand
 * above their tasks, and drawn once the account answers they would push the tasks down. Never longer than the page's frame.
 */
export function useOwnPagesHold(first: AttentionInboxResponse | undefined) {
  const { me } = useEmployeeLink();
  const [waited, setWaited] = useState(false);
  const drawn = !!first && !first.has_work && !first.setup && !first.unavailable.length;
  const holding = drawn && !waited && me.isLoading && !me.isFetched && !me.failureCount;
  useEffect(() => {
    if (!holding) return;
    const timer = setTimeout(() => setWaited(true), PAGE_HOLD_MS);
    return () => clearTimeout(timer);
  }, [holding]);
  return holding;
}

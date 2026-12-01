// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, vi } from "vitest";
import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { invalidateWhere, isInvalidated } from "../../../lib/query";
import { streamAccessQuery } from "../../../reference/audit/api";
import { restrictedStreamQuery } from "../api";

test("the live stream never re-reads a restricted stream page or marks it stale: each read records an access", async () => {
  const qc = new QueryClient();
  const reads = { stream: 0, access: 0 };
  const stream = { ...restrictedStreamQuery("events", 0, 25), queryFn: async () => ++reads.stream };
  const access = { ...streamAccessQuery, queryFn: async () => ++reads.access };
  const shown = [new QueryObserver(qc, stream), new QueryObserver(qc, access)];
  const off = shown.map(observer => observer.subscribe(() => {}));
  try {
    await vi.waitFor(() => expect(shown.map(observer => observer.getCurrentResult().data)).toEqual([1, 1]));
    // A reconnect that lost its place, a reset or an unmapped change re-reads everything else on screen.
    await invalidateWhere(qc, () => true);
    expect(reads).toEqual({ stream: 1, access: 2 });
    // Under an open sheet's hold the same frame only marks reads stale, and the sheet's close re-reads those.
    await invalidateWhere(qc, () => true, false);
    expect([isInvalidated(qc, stream), isInvalidated(qc, access)]).toEqual([false, true]);
  } finally { off.forEach(unsubscribe => unsubscribe()); qc.clear(); }
});

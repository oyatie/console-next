// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, vi } from "vitest";
import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { invalidatePaths, invalidateWhere } from "../../../lib/query";
import { setupAccountsQuery } from "../api";

test("the live stream never re-reads Home's account list, whose every read records an access; a command's re-read does", async () => {
  const qc = new QueryClient();
  let reads = 0;
  const shown = new QueryObserver(qc, { ...setupAccountsQuery, queryFn: async () => ++reads });
  const off = shown.subscribe(() => {});
  try {
    await vi.waitFor(() => expect(shown.getCurrentResult().data).toBe(1));
    // A colleague's change to any account arrives as a live invalidation of the account reads.
    await invalidateWhere(qc, (path) => path.startsWith("/api/v1/users"));
    expect(reads).toBe(1);
    // The viewer's own command that changes accounts still shows its result.
    await Promise.all(invalidatePaths(qc, ["/api/v1/users"]));
    expect(reads).toBe(2);
  } finally { off(); qc.clear(); }
});

// SPDX-License-Identifier: LicenseRef-Proprietary
import { InfiniteQueryObserver, QueryClient } from "@tanstack/react-query";
import { expect, test, vi } from "vitest";
import { cursorRead } from "../query";
import { holdsReady } from "./route-reads";

test("a real list's next-page read is told apart: it does not hold readiness, while its first read and a re-read do", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const gates: (() => void)[] = [];
  const page = (cursor: string | undefined) => new Promise<{ next_cursor: string | null }>(resolve =>
    gates.push(() => resolve({ next_cursor: cursor ? null : "c2" })));
  const observer = new InfiniteQueryObserver(client, { ...cursorRead("/api/v1/sample", {}, page) });
  const stop = observer.subscribe(() => undefined);
  try {
    const query = client.getQueryCache().getAll()[0]!;
    // The first read holds the screen until it answers.
    await vi.waitFor(() => expect(gates).toHaveLength(1));
    expect(holdsReady(query)).toBe(true);
    gates.shift()!();
    await vi.waitFor(() => expect(observer.getCurrentResult().isSuccess).toBe(true));
    // The next page, read as a list is scrolled or ahead of it, does not.
    const more = observer.fetchNextPage();
    await vi.waitFor(() => expect(gates).toHaveLength(1));
    expect(query.state.fetchStatus).toBe("fetching");
    expect(holdsReady(query)).toBe(false);
    gates.shift()!();
    await more;
    // A re-read of the loaded pages (after a command) holds it again.
    const again = observer.refetch();
    await vi.waitFor(() => expect(gates).toHaveLength(1));
    expect(holdsReady(query)).toBe(true);
    while (gates.length || query.state.fetchStatus !== "idle") {
      gates.shift()?.();
      await new Promise(resolve => setTimeout(resolve, 0));
    }
    await again;
  } finally {
    stop();
    client.clear();
  }
});

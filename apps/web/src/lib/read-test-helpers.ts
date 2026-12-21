// SPDX-License-Identifier: LicenseRef-Proprietary
/** A read as `useQuery` receives it: a descriptor from lib/query.ts plus its options. */
type Read = { enabled?: boolean } & Record<string, unknown>;

/**
 * Test-only stand-in for `useQuery`: answers each read from `answers` by its API path (the first entry of its key), so a
 * render test states what the server said without writing into a query cache. A read with no answer, or a disabled
 * one, stays pending.
 */
export const answerReads = (answers: ReadonlyMap<string, unknown>) => (read: Read) => {
  const [path] = (Object.values(read).find(Array.isArray) ?? []) as readonly unknown[];
  const data = read.enabled === false ? undefined : answers.get(String(path));
  const done = data !== undefined;
  return {
    data, error: null, isError: false, isPending: !done, isLoading: !done, isSuccess: done, isFetching: false, isFetched: done,
    isPlaceholderData: false, status: done ? "success" : "pending", fetchStatus: "idle", refetch: () => Promise.resolve(),
  };
};

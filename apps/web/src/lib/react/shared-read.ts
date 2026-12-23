// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQueryClient } from "@tanstack/react-query";
import { fetchSharedRead } from "../query";

/** Reads once when an action asks for it, joining the screen's own read of the same path. */
export function useSharedRead() {
  const client = useQueryClient();
  return <T>(descriptor: { queryKey: readonly unknown[]; queryFn: () => Promise<T> }, signal: AbortSignal) => fetchSharedRead(client, descriptor, signal);
}

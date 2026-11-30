// SPDX-License-Identifier: LicenseRef-Proprietary
import { useSyncExternalStore } from "react";
import { useQueryClient, type Query, type QueryClient } from "@tanstack/react-query";
import { cachedQueriesWithPrefix, isQueryForPrefix, queryParams } from "../query";

export interface CachedRecordSpec {
  path: string;
  match: (params: unknown) => boolean;
}

/** A completed read without usable data supersedes a previously returned record. */
export const unavailableRecord = Symbol("unavailable record");

function cachedRecord(qc: QueryClient, spec: CachedRecordSpec): unknown {
  let latest: Query | undefined;
  let lastAnswer = -1;
  for (const query of cachedQueriesWithPrefix(qc, spec.path)) {
    if (!spec.match(queryParams(query))) continue;
    const state = query.state;
    if (state.status === "pending") continue;
    const answered = state.status === "error" ? state.errorUpdatedAt : state.dataUpdatedAt;
    if (answered > lastAnswer || (answered === lastAnswer && state.status === "error")) {
      latest = query;
      lastAnswer = answered;
    }
  }
  return latest?.state.status === "error" ? unavailableRecord : latest?.state.data;
}

/** Subscribe to relevant cache answers without issuing reads. Project to a stable snapshot for React. */
export function useCachedRecordSnapshot<T>(
  specs: readonly (CachedRecordSpec | null)[],
  select: (read: (spec: CachedRecordSpec) => unknown) => T,
): T {
  const qc = useQueryClient();
  const snapshot = () => select(spec => cachedRecord(qc, spec));
  return useSyncExternalStore(
    cb => qc.getQueryCache().subscribe(event => {
      if (specs.some(spec => spec && isQueryForPrefix(event.query, spec.path))) cb();
    }),
    snapshot,
    snapshot,
  );
}

export function useCachedRecordData(spec: CachedRecordSpec | null): unknown {
  return useCachedRecordSnapshot([spec], read => spec ? read(spec) : undefined);
}

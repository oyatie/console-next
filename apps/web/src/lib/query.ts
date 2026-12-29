// Query descriptors whose keys derive from the API path: `[path, params]`. A command invalidates by
// path prefix, so a read is refreshed by every write under its path, and two screens asking the
// same path with the same params share one cache entry.
import { hashKey, isCancelledError, type FetchQueryOptions, type Query, type QueryClient } from "@tanstack/react-query";
export type { QueryClient } from "@tanstack/react-query";
import { api, unwrap } from "@console/api";
import type { AllPaths as paths } from "@console/api/pending";

type Gettable = { [P in keyof paths]: paths[P] extends { get: { parameters: unknown } } ? P : never }[keyof paths];
type Params<P extends Gettable> = paths[P]["get"]["parameters"];
type Data<P extends Gettable> = paths[P]["get"] extends { responses: { 200: { content: { "application/json": infer D } } } } ? D : never;

// The query's signal ends a first read nobody waits for any more (a date since replaced, a screen left) at the network.
// A re-read of an answered key never takes it: a taken signal has the last reader's leaving revert the cache to its copy
// from before a write. A bare `{ signal }` is a caller's own and is passed on.
type ReadContext = { client?: QueryClient; queryKey?: readonly unknown[]; signal?: AbortSignal };
const firstReadSignal = (context?: ReadContext) =>
  context?.client && context.queryKey && context.client.getQueryData(context.queryKey) !== undefined ? undefined : context?.signal;

/** Cancels a read in flight, keyed as the read itself is: its answer never lands (lib/react/idle-prefetch). */
export const cancelRead = (client: QueryClient, read: { queryKey: readonly unknown[] }) => client.cancelQueries({ queryKey: read.queryKey });

/**
 * A GET as a query: the key is the path template and its params.
 * `init` is optional even where the path needs params (the server answers 4xx); type it per
 * path with openapi-fetch's MaybeOptionalInit if a missed param ever ships.
 */
export const get = <P extends Gettable>(path: P, init?: { params: Params<P> }) => ({
  queryKey: [path, init?.params ?? null] as const,
  queryFn: (context?: ReadContext) =>
    unwrap(api.GET(path, { ...init, signal: firstReadSignal(context) } as never)) as Promise<Data<P>>,
});

/** A read the API client wraps (not a plain GET), keyed by its path all the same. */
export const read = <T>(path: string, queryFn: (context?: { signal?: AbortSignal }) => Promise<T>, params?: unknown) => ({ queryKey: [path, params ?? null] as const, queryFn });

type SharedRead<T> = Pick<FetchQueryOptions<T>, "retry"> & { queryKey: readonly unknown[]; queryFn: () => Promise<T> };

export async function fetchSharedRead<T>(client: QueryClient, descriptor: SharedRead<T>, signal?: AbortSignal) {
  for (;;) {
    try {
      return await client.fetchQuery({ retry: false, ...descriptor, staleTime: 0 });
    } catch (error) {
      // The caller's own query was cancelled (its readers left): nobody waits for the answer, so nothing reads again.
      if (!isCancelledError(error) || signal?.aborted) throw error;
      // A live invalidation replaced the shared request (silent), or its last reader left and it was aborted while the
      // caller still waits (a remount in one commit): join its replacement or read again, else use its settled answer.
      const latest = client.getQueryState<T>(descriptor.queryKey);
      if (!error.silent || (latest && latest.fetchStatus !== "idle")) continue;
      if (latest?.status === "success") return latest.data;
      throw latest?.error ?? new Error("Shared read cancelled", { cause: error });
    }
  }
}

/** Asks for what a screen will read before it is drawn, on a mounted read's terms: a fault is retried, and the screen shows what stays failed. */
export const askAhead = (client: QueryClient, ...reads: FetchQueryOptions[]) => {
  for (const read of reads) void client.prefetchQuery({ retry: client.getDefaultOptions().queries?.retry, ...read });
};

/**
 * `enabled` for a reader whose gate turns on after mount (a route that finished loading, a case that arrived, a view
 * picked). Turning `enabled` on refetches a read that already failed with nothing to show, skipping retryOnMount, and
 * puts it back to pending for every screen reading it: drawn screens fall back to loading and their reads restart.
 * So a read in that state stays failed until a person retries it or a live change invalidates it.
 */
export const joinLate = (gate: boolean) => (query: { state: { status: string; data: unknown } }) =>
  gate || (query.state.status === "error" && query.state.data === undefined);

/** Page reads stay live; a rail snapshot refreshes on navigation and successful command invalidation. */
export const navigationRead = <T extends { queryKey: readonly unknown[] }>(descriptor: T) => ({
  ...descriptor,
  queryKey: [...descriptor.queryKey, "navigation"] as const,
  meta: { navigation: true },
  refetchOnWindowFocus: false,
  refetchOnReconnect: false,
  refetchOnMount: "always" as const,
  retry: false,
});

/** Every path prefix of an API path ("/api/v1/employees" for "/api/v1/employees/{id}"). */
type Prefix<S extends string> = S extends `${infer H}/${infer T}` ? H | `${H}/${Prefix<T>}` : S;
/** "/api/v1" still type-checks (invalidates every read); narrow it if a command ever passes it. */
export type PathPrefix = Exclude<Prefix<keyof paths & string>, "" | "/api">;

/** A query's API path for commands that refresh that read and its lists. */
export const queryPath = (q: { queryKey: readonly [PathPrefix, ...unknown[]] }) => q.queryKey[0];

/**
 * A background read (`meta.background`: a count the shell shows on every page) never runs ahead of the page's own
 * reads. An invalidation marks it stale at once and re-reads it once after invalidations have been quiet for a
 * moment, so a command's own re-reads and the live stream's echo of that command are answered first.
 */
export const BACKGROUND_SETTLE_MS = 1500;
const LIVE_MAX_PAGES = 10;
const isBackground = (q: Query) => q.meta?.background === true;
const isDeepCursor = (q: Query) => {
  const pages = (q.state.data as { pages?: unknown } | undefined)?.pages;
  return Array.isArray(pages) && pages.length > LIVE_MAX_PAGES;
};
let settling: ReturnType<typeof setTimeout> | undefined;
const invalidate = (qc: QueryClient, match: (q: Query) => boolean, refetch = true) => {
  if (refetch && qc.getQueryCache().findAll({ predicate: (q) => match(q) && isBackground(q) }).length > 0) {
    void qc.invalidateQueries({ predicate: (q) => match(q) && isBackground(q), refetchType: "none" });
    clearTimeout(settling);
    settling = setTimeout(() => void qc.refetchQueries({ type: "active", predicate: (q) => isBackground(q) && q.state.isInvalidated }), BACKGROUND_SETTLE_MS);
  }
  return qc.invalidateQueries({ predicate: (q) => match(q) && !(refetch && isBackground(q)), refetchType: refetch ? "active" : "none" });
};

/** A derived key whose path is `prefix` or under it (a sibling like "/api/v1/employees-x" is not). */
export const underPath = (prefix: string) => ([k]: readonly unknown[]) => typeof k === "string" && (k === prefix || k.startsWith(prefix + "/"));

/**
 * Marks stale (and refetches if shown) every query whose path is `prefix` or under it, except those under `done` (a
 * command's earlier prefixes: a read re-read twice has its first fetch cancelled, ending a wait on it before it lands).
 */
const invalidatePath = (qc: QueryClient, prefix: PathPrefix, done: readonly PathPrefix[] = []) =>
  invalidate(qc, (q) => underPath(prefix)(q.queryKey) && !done.some((d) => underPath(d)(q.queryKey)));
/** The shown reads the menu is drawn from (`meta.rail`) under any of `prefixes`. */
const railReads = (qc: QueryClient, prefixes: readonly PathPrefix[], fetchStatus?: "fetching") =>
  qc.getQueryCache().findAll({ type: "active", fetchStatus, predicate: (q) => q.meta?.rail === true && prefixes.some((prefix) => underPath(prefix)(q.queryKey)) });
/**
 * Each command's reads once, by the first of `prefixes` that covers it; one promise per prefix, in order. The menu's
 * reads are asked first: the command stays pending on them (landRail), and a browser sends only a few reads at a time.
 */
export const invalidatePaths = (qc: QueryClient, prefixes: readonly PathPrefix[]) => {
  const reads: Promise<void>[] = [];
  const ask = (p: PathPrefix, i: number) => (reads[i] ??= invalidatePath(qc, p, prefixes.slice(0, i)));
  prefixes.forEach((p, i) => railReads(qc, [p])[0] && ask(p, i));
  prefixes.forEach(ask);
  return reads;
};

let railRevision = 0;
const railListeners = new Set<() => void>();
/** Counts commands that re-read a read the menu is drawn from (`meta.rail`): the shell redraws its menu with each one. */
export const railRefreshed = {
  get: () => railRevision,
  subscribe(l: () => void) {
    railListeners.add(l);
    return () => void railListeners.delete(l);
  },
};
/**
 * Waits for the menu's reads this command's invalidation is re-reading, then has the shell redraw its menu, so an entry
 * the command made ready lands with its result instead of moving the menu at a later screen.
 */
export async function landRail(qc: QueryClient, prefixes: readonly PathPrefix[]) {
  const fetching = () => railReads(qc, prefixes, "fetching");
  let rail = fetching();
  if (!rail.length) return;
  // The live stream's echo of this command's write can cancel the re-read awaited here for a newer one: wait for that.
  while (!(await Promise.allSettled(rail.map((q) => q.promise))).some((r) => r.status === "fulfilled")) {
    rail = fetching();
    // A failed re-read keeps the menu as drawn: the shell's fault fallback is for a cold load, not a mid-page redraw.
    if (!rail.length) return;
  }
  railRevision++;
  railListeners.forEach((l) => l());
}

/**
 * Marks stale (and, unless `refetch` is false, refetches if shown) every query whose derived key passes `match`:
 * the live stream's invalidations (lib/live), which speak in `(path template, params)` and never touch the cache.
 * Navigation snapshots wait for a successful command's invalidatePaths or the next navigation. An audited read
 * (`meta.audited`: each fetch records an access) is neither marked stale nor re-read: only a person asks again.
 */
export const invalidateWhere = (qc: QueryClient, match: (path: string, params: unknown) => boolean, refetch = true) => {
  const predicate = (q: Query) => !q.meta?.navigation && !q.meta?.audited && typeof q.queryKey[0] === "string" && match(q.queryKey[0], q.queryKey[1]);
  if (refetch && qc.getQueryCache().findAll({ predicate: (q) => predicate(q) && isDeepCursor(q) }).length > 0) {
    void qc.invalidateQueries({ predicate: (q) => predicate(q) && isDeepCursor(q), refetchType: "none" });
  }
  return invalidate(qc, (q) => predicate(q) && !(refetch && isDeepCursor(q)), refetch);
};

/** Whether a read on screen now (an active query) has a derived key that passes `match`. */
export const shownWhere = (qc: QueryClient, match: (path: string, params: unknown) => boolean) =>
  qc.getQueryCache().findAll({ type: "active", predicate: (q) => typeof q.queryKey[0] === "string" && match(q.queryKey[0], q.queryKey[1]) }).length > 0;

/**
 * A read re-run on open (`refetchOnMount: "always"`) as QueryState's `q`: pending until that read lands, so a
 * confirmation never shows the cached copy (a count or names that predate a change made since).
 */
export const freshOnOpen = <R extends { isFetchedAfterMount: boolean; isError: boolean; isFetching: boolean; data: unknown }>(q: R) => ({
  ...q,
  isPending: !q.isFetchedAfterMount && !(q.isError && !q.isFetching),
  data: q.isFetchedAfterMount ? (q.data as R["data"]) : undefined,
});

/**
 * Keyset pages of a list GET (`cursor` in, `next_cursor` out) as an infinite query: rows stay put while new ones
 * arrive (the attendance month grid). Keyed apart from the plain GET ("cursor").
 */
export const cursorRead = <T>(path: string, query: object, queryFn: (cursor: string | undefined, signal?: AbortSignal) => Promise<T>) => ({
  queryKey: [path, { query }, "cursor"] as const,
  // Taking the signal makes a cancelled query abort, so every callback passes it to its request.
  queryFn: ({ pageParam, signal }: { pageParam: string | undefined; signal?: AbortSignal }) => queryFn(pageParam, signal),
  initialPageParam: undefined as string | undefined,
  getNextPageParam: (last: T) => (last as { next_cursor?: string | null }).next_cursor ?? undefined,
});

export const cursorPages = <P extends Gettable>(path: P, query: object) => cursorRead<Data<P>>(path, query, (cursor, signal) =>
  unwrap(api.GET(path, { params: { query: { ...query, cursor } }, signal } as never)) as Promise<Data<P>>);

/**
 * Offset-paginated list GET (`offset` + `limit` in, `{ items, offset, total }` out) as an infinite query.
 * Keyed apart from the plain GET ("offset").
 */
export const offsetRead = <T extends { offset: number; items: readonly unknown[]; total: number }>(
  path: string,
  query: object,
  queryFn: (offset: number, signal?: AbortSignal) => Promise<T>,
) => ({
  queryKey: [path, { query }, "offset"] as const,
  // As in cursorRead: the callback passes the signal to its request.
  queryFn: ({ pageParam, signal }: { pageParam: number; signal?: AbortSignal }) => queryFn(pageParam, signal),
  initialPageParam: 0,
  getNextPageParam: (last: T) =>
    last.items.length > 0 && last.offset + last.items.length < last.total
      ? last.offset + last.items.length
      : undefined,
});

/** A query descriptor's cache entry was invalidated by a command since it was last read (it re-reads on next use). */
export const isInvalidated = (qc: QueryClient, q: { queryKey: readonly unknown[] }) => qc.getQueryState(q.queryKey)?.isInvalidated ?? false;

/** Stable identity for a read when one mounted screen changes its path or coordinates. */
export const readIdentity = (q: { queryKey: readonly unknown[] }) => hashKey(q.queryKey);

/** Cached queries whose derived path matches `prefix` without issuing network reads. */
export const cachedQueriesWithPrefix = (qc: QueryClient, prefix: string) =>
  qc.getQueryCache().findAll({ predicate: (q) => q.queryKey[0] === prefix });

/** The derived API path of a cache entry; unrelated non-path keys have no row authority. */
export const cachedQueryPath = (q: Query) => typeof q.queryKey[0] === "string" ? q.queryKey[0] : undefined;

/** True when a cached query belongs to `prefix`. */
export const isQueryForPrefix = (q: Query, prefix: string) => q.queryKey[0] === prefix;

/** Derived params object stored alongside a query's path in its key. */
export const queryParams = (q: Query): unknown => q.queryKey[1];

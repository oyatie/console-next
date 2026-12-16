import { useEffect, useMemo, useState } from "react";
import { keepPreviousData, useInfiniteQuery, useQuery, useQueryClient, type QueryKey } from "@tanstack/react-query";
import type { components, paths } from "@console/api/schema";
import { cursorPages, get } from "../../../lib/query";
import { useFreshOnArrival } from "../../../lib/react/arrival";
import { todayKst } from "../../../lib/pure/today";
import { MAX_LINES } from "../domain/bulk";
import { facetQueries, railReviewCounts, reviewCounts, reviewTotals, statusCounts, statusTotals } from "../domain/roster";
import { orderedQuery, type OrderedRoster } from "../domain/roster-order";

type Employee = components["schemas"]["Employee"];
type FacetQuery = NonNullable<paths["/api/v1/employees/facets"]["get"]["parameters"]["query"]>;
/** `display.page_size` (data-display §9). */
export const PAGE = 100;
/** `bulk.max_lines`: the bulk lifecycle command takes up to this many employees. */
export const BULK_MAX = MAX_LINES;
/** Rows read ahead in the background while the page is idle, so scrolling meets loaded rows; past this, rows load on approach. */
export const PREFETCH_ROWS = 2000;

/** Whether an idle moment reads the next page: more to read, no read in flight or settling, and under PREFETCH_ROWS. */
export const idlePrefetch = (s: { loaded: number; hasNext: boolean; fetching: boolean; settling: boolean }) =>
  s.hasNext && !s.fetching && !s.settling && s.loaded < PREFETCH_ROWS;

/** Runs `run` in the browser's next idle moment (a short timer where there is no idle callback); returns its cancel. */
export function scheduleIdle(run: () => void): () => void {
  if (typeof requestIdleCallback === "function") {
    const id = requestIdleCallback(run);
    return () => cancelIdleCallback(id);
  }
  const id = setTimeout(run, 200);
  return () => clearTimeout(id);
}

/**
 * Reads the roster ahead one page per idle moment (idlePrefetch). Every loaded page is re-read when a command
 * invalidates the list, so the cap also bounds that cost: at most PREFETCH_ROWS / PAGE reads. A read ahead still in
 * flight when people are picked (`holding`) is cancelled, so its rows never land under that press and move the
 * selection bar. Returns whether its own read is in flight: the "loading more" pill is for a reader who reached the end.
 */
export function useIdlePrefetch(list: { hasNextPage: boolean; isFetching: boolean; fetchNextPage: () => Promise<unknown> }, listKey: QueryKey, loaded: number, settling: boolean, holding: boolean) {
  const client = useQueryClient();
  const [ahead, setAhead] = useState(false);
  const go = idlePrefetch({ loaded, hasNext: list.hasNextPage, fetching: list.isFetching, settling: settling || holding });
  const { fetchNextPage } = list;
  useEffect(() => (go ? scheduleIdle(() => {
    setAhead(true);
    void fetchNextPage().finally(() => setAhead(false));
  }) : undefined), [go, fetchNextPage]);
  // Only a hold cancels: a filter change has a new key, whose first read must never be cancelled here.
  const cancelAhead = holding && ahead;
  useEffect(() => {
    if (cancelAhead) void client.cancelQueries({ queryKey: listKey });
  }, [cancelAhead, client, listKey]);
  return ahead;
}

const NONE: Employee[] = [];
const employees = (query: object) => get("/api/v1/employees", { params: { query } });

/**
 * The roster's reads. Rows: cursor pages of 100 that never re-read on focus or polling (that would re-read every
 * loaded page, ~30 reads per Alt-Tab at 3,000 rows); only a command's invalidation reloads them. Counts: two facet
 * reads (domain/roster facetQueries), which do follow focus and polling; the list filter's total is the probe, so a
 * change by someone else shows as a banner instead of reshuffling the rows under the cursor.
 */
export function useRoster(f: OrderedRoster, soonDays: number | undefined, windowSettled = soonDays !== undefined) {
  const today = todayKst();
  // Only the upcoming-contract filter needs the tenant window to select its rows.
  const rowsEnabled = windowSettled || !f.review.includes("contractSoon");
  const query = rowsEnabled ? orderedQuery(f, today, soonDays) : {};
  const read = cursorPages("/api/v1/employees", { ...query, limit: PAGE });
  const list = useInfiniteQuery({
    ...read,
    enabled: rowsEnabled,
    placeholderData: keepPreviousData,
    refetchOnWindowFocus: false,
    refetchInterval: false,
    // Coming back re-reads the pages only if a command changed people meanwhile; age alone shows the banner.
    refetchOnMount: (q) => q.state.isInvalidated,
  });
  // A command can update cached pages while scrolling: keep one row per person.
  const rows: Employee[] = useMemo(() => {
    const seen = new Set<string>();
    return (list.data?.pages ?? []).flatMap((p) => p.items).filter((e) => !seen.has(e.id) && seen.add(e.id));
  }, [list.data]);
  const total = list.data?.pages[0]?.total;
  // Rows a command changed since they were cached are re-read on arrival: until that read lands they are not shown,
  // or the new people would land under a pointer already aimed at a row. Latched, so a later re-read keeps the rows.
  const [arrived, setArrived] = useState(false);
  if (!arrived && windowSettled && !list.isFetching) setArrived(true);
  const rereading = !windowSettled || (!arrived && !list.isFetchedAfterMount);
  // A sort keeps the same people on screen until their new order arrives.
  const filterKey = JSON.stringify({ ...query, sort: undefined });
  const [loadedFilter, setLoadedFilter] = useState(filterKey);
  if (!list.isPlaceholderData && loadedFilter !== filterKey) setLoadedFilter(filterKey);
  // Keep the search mounted during a filter read, without offering the previous filter's people.
  const waiting = rereading || list.isPlaceholderData;
  const replacing = rereading || (list.isPlaceholderData && loadedFilter !== filterKey);
  // The facets read takes the same status filter as the list, PRE_HIRE included (read_filters.rs); its OpenAPI enum
  // has not caught up with the list's, hence the cast.
  const facets = (windowSettled ? facetQueries({ ...f, sort: undefined }, today, soonDays) : { list: {}, review: {} }) as unknown as Record<"list" | "review", FacetQuery>;
  // Counts a command changed since they were cached are shown only once re-read (as the rows): the old ones would
  // redraw the filter chips under the pointer when the new ones land.
  const probeRead = get("/api/v1/employees/facets", { params: { query: facets.list } });
  const reviewRead = get("/api/v1/employees/facets", { params: { query: facets.review } });
  const probe = useFreshOnArrival(useQuery({ ...probeRead, enabled: windowSettled }), probeRead);
  const review = useFreshOnArrival(useQuery({ ...reviewRead, enabled: windowSettled }), reviewRead);
  /** A count read after the rows says this filter moved (someone else added or changed people); an older one never does. */
  const changed = !f.ids?.length && windowSettled && total !== undefined && probe.data !== undefined && probe.data.total !== total && !list.isFetching && probe.dataUpdatedAt > list.dataUpdatedAt;
  // An empty list that the counts say has people (an import from another tab) re-reads at once: no row is under the pointer.
  const { refetch } = list;
  useEffect(() => {
    if (changed && total === 0) void refetch();
  }, [changed, total, refetch]);
  return {
    list,
    /** The rows' query key, so a read ahead can be cancelled (useIdlePrefetch). */
    listKey: read.queryKey,
    /** Pause pagination during the first read, a filter or sort change, and the re-read after a command. */
    loading: list.isPending || waiting,
    rows: replacing ? NONE : rows,
    total: replacing ? undefined : total,
    changed,
    status: { totals: statusTotals(statusCounts(windowSettled ? probe.data?.status : undefined)), failed: statusCounts().map(() => windowSettled && probe.isError) },
    review: { totals: reviewTotals(reviewCounts(windowSettled ? review.data?.review : undefined)), failed: reviewCounts().map(() => windowSettled && review.isError) },
    railCounts: windowSettled ? railReviewCounts(review.data?.review) : { inProbation: undefined, addressMissing: undefined },
    facets: windowSettled ? probe.data : undefined,
    reviewFacets: windowSettled ? review.data : undefined,
    query,
  };
}

/** The most rows one `GET /employees` returns. */
const LIST_MAX = 1000;

/**
 * Every person matching the filter, once `on`: a select-all-matching selection becomes ids when the bulk dialog
 * opens, so its count and names are seen before commit. Reads the whole total (not just BULK_MAX), because the
 * caller drops the exclusions afterwards and the filter may have grown since select-all was offered.
 */
export function useMatching(query: object, total: number | undefined, on: boolean) {
  return useQuery({ ...employees({ ...query, limit: Math.min(total ?? BULK_MAX, LIST_MAX) }), enabled: on && total !== undefined });
}

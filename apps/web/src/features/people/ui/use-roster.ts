import { useEffect, useMemo, useState } from "react";
import { keepPreviousData, useInfiniteQuery, useQuery } from "@tanstack/react-query";
import type { components, paths } from "@console/api/schema";
import { cursorPages, get, read } from "../../../lib/query";
import { allMatchingEmployees } from "../api/matching";
import { useFreshOnArrival } from "../../../lib/react/arrival";
import { todayKst } from "../../../lib/pure/today";
import { keepPlaces } from "../domain/places";
import { facetQueries, railReviewCounts, reviewCounts, reviewTotals, statusCounts, statusTotals } from "../domain/roster";
import { orderedQuery, type OrderedRoster } from "../domain/roster-order";

type Employee = components["schemas"]["Employee"];
type FacetQuery = NonNullable<paths["/api/v1/employees/facets"]["get"]["parameters"]["query"]>;
/** `display.page_size` (data-display §9). */
export const PAGE = 100;
/** Rows read ahead in the background while the page is idle (lib/react/idle-prefetch), so scrolling meets loaded rows; past this, rows load on approach. */
export const PREFETCH_ROWS = 2000;

const NONE: Employee[] = [];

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
  // The tree keeps its places while a new filter's counts load: rows leaving and coming back would move it under the pointer.
  const [places, setPlaces] = useState(probe.data);
  // Every place a visit has drawn for the day it looks at, the emptied ones included (keepPlaces).
  const [seen, setSeen] = useState<{ asOf: typeof f.asOf; places: Parameters<typeof keepPlaces>[0] }>({ asOf: f.asOf, places: probe.data });
  if (probe.data && places !== probe.data) {
    setPlaces(probe.data);
    setSeen({ asOf: f.asOf, places: keepPlaces(seen.asOf === f.asOf ? seen.places : undefined, probe.data) });
  }
  const [placesRead, setPlacesRead] = useState(false);
  if (!placesRead && (probe.data || probe.isError)) setPlacesRead(true);
  // A typed name narrows every count, so the places it names are counted without it: what the list held before it was typed.
  const unnamed = get("/api/v1/employees/facets", { params: { query: facetQueries({ ...f, q: undefined, sort: undefined }, today, soonDays).list as FacetQuery } });
  const everywhere = useQuery({ ...unnamed, enabled: windowSettled && Boolean(f.q) }).data;
  /** A count read after the rows says this filter moved (someone else added or changed people); an older one never does. */
  const changed = !f.ids?.length && windowSettled && total !== undefined && probe.data !== undefined && probe.data.total !== total && !list.isFetching && probe.dataUpdatedAt > list.dataUpdatedAt;
  // An empty list that the counts say has people (an import from another tab) re-reads at once: no row is under the pointer.
  const { refetch } = list;
  useEffect(() => {
    if (changed && total === 0) void refetch();
  }, [changed, total, refetch]);
  return {
    list,
    /** The rows' read, so a read ahead of it can be cancelled (lib/react/idle-prefetch). */
    listRead: read,
    /** Pause pagination during the first read, a filter or sort change, and the re-read after a command. */
    loading: list.isPending || waiting,
    rows: replacing ? NONE : rows,
    total: replacing ? undefined : total,
    changed,
    /** The filter without its sort: a count drawn for it is another count once this changes. */
    filterKey,
    status: { totals: statusTotals(statusCounts(windowSettled ? probe.data?.status : undefined)), failed: statusCounts().map(() => windowSettled && probe.isError) },
    review: { totals: reviewTotals(reviewCounts(windowSettled ? review.data?.review : undefined)), failed: reviewCounts().map(() => windowSettled && review.isError) },
    railCounts: windowSettled ? railReviewCounts(review.data?.review) : { inProbation: undefined, addressMissing: undefined },
    facets: windowSettled ? probe.data : undefined,
    places,
    placesSeen: seen.places,
    /** The counts have not answered on this visit: a tree drawn before them would grow by the departments they bring. */
    placesUnread: !placesRead,
    everywhere: f.q ? everywhere : undefined,
    reviewFacets: windowSettled ? review.data : undefined,
    query,
  };
}

/**
 * Every person matching the filter, once `on`: a select-all-matching selection becomes ids when the bulk dialog
 * opens, so its count and names are seen before commit. Reads the whole filter, page after page, because the caller
 * drops the exclusions afterwards and the filter may have grown since select-all was offered.
 */
export function useMatching(query: object, total: number | undefined, on: boolean, open: number) {
  // Keyed by the dialog's open (unique across mounts): each open reads afresh, with no earlier answer (cached, or kept
  // after a failed or paused read) to fall back on. An open's list is dropped once nothing watches it.
  return useQuery({ ...read("/api/v1/employees", (context) => allMatchingEmployees(query, context?.signal), { query, all: true, open }), enabled: on && total !== undefined, gcTime: 0 });
}

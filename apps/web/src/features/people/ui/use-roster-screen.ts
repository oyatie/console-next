// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useLayoutEffect, useRef, useState, type SetStateAction } from "react";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi, useLocation } from "@tanstack/react-router";
import type { EmployeeViewFilters } from "@console/api/pending";
import { rosterWindowQuery } from "../api/roster";
import { editable, rowById } from "../../../ui/long-table/row-keys";
import { whenRowsDrawn } from "../../../ui/long-table/rows-drawn";
import { NO_SELECTION, type Selection } from "../../../ui/long-table/selection";
import { focusSoon } from "../../../lib/react/announce";
import { columnSelection } from "../../../lib/react/use-column-selection";
import { todayKst } from "../../../lib/pure/today";
import { useReasonCodesReady } from "../../../lib/reason-codes";
import { unitsQuery } from "../../../reference/org/api";
import { activeView, enterTarget, joinReview, parseIds, parseReview, parseStatus, type Review, type StatusView } from "../domain/roster";
import { parseOrder, type RosterOrder } from "../domain/roster-order";
import { useRoster } from "./use-roster";
import { useRosterColumns } from "./use-roster-columns";
import type { ExitView } from "./exit-tabs";
import type { Hired } from "./roster-hired-filter";
import type { EmpType } from "./roster-console-data";
import { bulkReceipt, signedInAccount, type BulkBatch } from "../api/bulk-receipt";
import { bulkSelection } from "./use-bulk-selection";

const route = getRouteApi("/app/people");

/**
 * Where the roster was, kept in memory (never the URL or storage: the search may be a person's name) so Back from
 * a record restores the search, the scroll position, the row the user came from and the people picked. Keyed by the URL
 * filters, and kept only for a return to the same history entry: a new visit starts with no search.
 * the scroll is restored while the loaded pages are still cached (gcTime, 5 min); past that only page 1
 * comes back and the position is clamped to it.
 */
let memory: { key: string; q: string; top: number; row: string | null; sel?: { by: string | undefined; picked: Selection }; entry?: string } | null = null;
const listened = new WeakSet<HTMLElement>();
// A write with no entry (made while the router's location is already another page's) keeps the entry it had.
const remember = (key: string, q: string, patch: Partial<NonNullable<typeof memory>>) => void (memory = { ...(memory?.key === key ? memory : { key, q, top: 0, row: null }), ...patch, entry: patch.entry ?? memory?.entry });

const own = (sel: Selection) => (sel.kind === "ids" && sel.ids.size > 0 ? { by: signedInAccount(), picked: sel } : undefined);

/** URL, reads, commands and restoration shared by the roster screen. */
export function useRosterScreen() {
  const contractWindow = useQuery(rosterWindowQuery);
  const soonDays = contractWindow.isError ? undefined : contractWindow.data;
  const search = route.useSearch();
  const navigate = route.useNavigate();
  const today = todayKst();
  const status = parseStatus(search.status);
  const review = parseReview(search.review);
  const inProbation = Boolean(search.inProbation);
  const addressMissing = Boolean(search.addressMissing);
  const { unit, hiredFrom, hiredTo } = search;
  const ids = parseIds(search.ids);
  const { sel: open, sel2: openUnit, select, selectRelated, full, expand, restore } = columnSelection(search, navigate);
  const unitTrigger = useRef<HTMLButtonElement | null>(null);
  const unitItems = useQuery({ ...unitsQuery, enabled: Boolean(openUnit) }).data?.items ?? [];
  const selectedUnit = openUnit ? unitItems.find((u) => u.id === openUnit) : undefined;
  const sort = parseOrder(search.sort);
  const key = JSON.stringify([status, review, inProbation, addressMissing, unit ?? null, ids, hiredFrom, hiredTo, sort]);
  // The router moves its location to a page being opened before the roster leaves the screen: only the roster's own
  // location names its history entry.
  const path = route.useMatch({ select: (m) => m.pathname });
  const entry = useLocation({ select: (l) => (l.pathname === path ? l.state.__TSR_key : undefined) });
  const [back] = useState(() => (memory?.key === key && memory.entry === entry ? memory : null));
  const [q, setQ] = useState(back?.q ?? "");
  const [jump, setJump] = useState<string | null>(null);
  const [exitView, setExitView] = useState<ExitView>("kept");
  // The search sits in the filter band, mounted before the table hands it there.
  const [findSlot, setFindSlot] = useState<HTMLElement | null>(null);
  // The people picked by hand come back with the filters, for the same account, unless a bulk command has just
  // recorded them. A select-all is not kept: the letter, types and date it was taken under are not in the key.
  // Those a workspace was opened on come back from it (bulkSelection.ticks), a select-all as the people it was then.
  const href = useLocation({ select: (l) => l.href });
  const [sel, setPicked] = useState<Selection>(() => (bulkReceipt.peek() ? NO_SELECTION : bulkSelection.ticks(href, back?.sel && back.sel.by === signedInAccount() ? back.sel.picked : NO_SELECTION)));
  const setSel = (next: Selection) => {
    bulkSelection.release();
    remember(key, q, { entry, sel: own(next) });
    setPicked(next);
  };
  // Taken once the roster has mounted: a render thrown away before then must still find it.
  const [arrived] = useState(bulkReceipt.peek);
  useEffect(() => bulkReceipt.clear(), []);
  // The last bulk appointment's record, until the filters change.
  const [recorded, setRecorded] = useState(arrived?.message);
  // The last bulk appointment, rescindable as one.
  // The batches a bulk act was recorded as (one per request of the server's cap), rescinded together.
  const [batches, setBatches] = useState<BulkBatch[]>(arrived?.batches ?? []);
  const [rescinding, setRescinding] = useState(false);
  const [empTypes, setEmpTypesState] = useState<Set<EmpType>>(() => new Set());
  const [activeChosung, setActiveChosungState] = useState<string | null>(null);
  const [asOf, setAsOfState] = useState<string | undefined>(undefined);
  // The rescission sheet's reasons, read before its button shows, so nothing lands under the pointer when it opens.
  const rescindReady = useReasonCodesReady(batches.length ? "lifecycle_cancel" : null);
  const employmentTypes = empTypes.size > 0 ? [...empTypes].sort() : undefined;
  const r = useRoster(
    {
      status,
      review,
      ...(inProbation ? { inProbation: true } : {}),
      ...(addressMissing ? { addressMissing: true } : {}),
      unit,
      ...(ids.length > 0 ? { ids } : {}),
      q,
      sort,
      employmentTypes,
      chosung: activeChosung ?? undefined,
      hiredFrom,
      hiredTo,
      asOf,
    },
    soonDays,
    !contractWindow.isPending,
  );
  const view = useRosterColumns();
  // The memory always describes the current filters (a new filter starts at the top) and the people ticked in this visit,
  // not in an earlier one to the same address.
  useEffect(() => remember(key, q, { entry, q, sel: own(sel) }), [key, q, entry, sel]);

  const setEmpTypes = (next: SetStateAction<Set<EmpType>>) => {
    if (sel.kind === "all") setSel(NO_SELECTION);
    setRecorded(undefined);
    setEmpTypesState(next);
  };
  const setActiveChosung = (next: string | null) => {
    if (sel.kind === "all") setSel(NO_SELECTION);
    setRecorded(undefined);
    setActiveChosungState(next);
  };
  const setAsOf = (next: string | undefined) => {
    if (sel.kind === "all") setSel(NO_SELECTION);
    setRecorded(undefined);
    setAsOfState(next && next !== today ? next : undefined);
  };

  const setFilter = (f: {
    status?: StatusView;
    review?: Review[];
    inProbation?: boolean;
    addressMissing?: boolean;
    unit?: string | null;
    ids?: string | null;
    hired?: Hired;
    sort?: RosterOrder;
  }) => {
    // A select-all selection is a saved query: a new filter would silently mean other people.
    if (sel.kind === "all") setSel(NO_SELECTION);
    setRecorded(undefined);
    void navigate({
      search: (prev) => ({
        ...prev,
        sel: undefined,
        sel2: undefined,
        ...(f.status && { status: f.status === "current" ? undefined : f.status }),
        ...(f.review && { review: joinReview(f.review) }),
        ...(f.inProbation !== undefined && { inProbation: f.inProbation ? true : undefined }),
        ...(f.addressMissing !== undefined && { addressMissing: f.addressMissing ? true : undefined }),
        ...(f.unit !== undefined && { unit: f.unit ?? undefined }),
        ...(f.ids !== undefined && { ids: f.ids ?? undefined }),
        ...(f.hired && { hiredFrom: f.hired.from, hiredTo: f.hired.to }),
        ...(f.sort && { sort: f.sort === "name" ? undefined : f.sort }),
      }),
      replace: true,
    });
  };
  // Typing filters (`go` false); Enter, and the Classic table's find (run on Enter), also opens the one person whose
  // employee number the text is exactly. Opening as it is typed would open E-12 on the way to E-123.
  const find = (text: string, go = true) => {
    const v = text.trim();
    if (sel.kind === "all" && v !== q) setSel(NO_SELECTION);
    // The letters are not drawn while a name is typed, so none may still be narrowing the list.
    if (v) setActiveChosungState(null);
    setQ(v);
    setJump(go ? v || null : null);
    remember(key, q, { entry, q: v, top: 0 });
    void navigate({ search: (prev) => ({ ...prev, sel: undefined, sel2: undefined }), replace: true });
  };
  const reset = () => {
    setSel(NO_SELECTION);
    setEmpTypesState(new Set());
    setActiveChosungState(null);
    setAsOfState(undefined);
    find("");
    setFilter({ status: "current", review: [], inProbation: false, addressMissing: false, unit: null, ids: null, hired: {} });
    focusSoon("people-title");
  };
  // A saved view holds the URL filters; applying one starts over from them, as a reset does.
  const viewFilters: EmployeeViewFilters = { status, review: joinReview(review), unit, sort };
  const applyView = (filters: EmployeeViewFilters) => {
    setSel(NO_SELECTION);
    setEmpTypesState(new Set());
    setActiveChosungState(null);
    find("");
    setFilter({
      status: parseStatus(filters.status),
      review: parseReview(filters.review),
      inProbation: false,
      addressMissing: false,
      unit: filters.unit ?? null,
      ids: null,
      hired: {},
      sort: parseOrder(filters.sort),
    });
    focusSoon("people-title");
  };
  const closePaste = () => void navigate({ search: (prev) => ({ ...prev, bulk: undefined }), replace: true });
  const bulkDone = (message: string, recordedBatches: BulkBatch[] = []) => {
    setSel(NO_SELECTION);
    setRecorded(message);
    setBatches(recordedBatches);
    if (search.bulk) closePaste();
    // The selection bar (and the control that had focus) goes with the selection: focus the page heading.
    focusSoon("people-title");
  };
  const openRecord = (id: string) => {
    remember(key, q, { entry, row: id });
    void navigate({ to: "/people/$id", params: { id } });
  };

  // Enter on a search opens its one match, or the one person whose employee number it is exactly. It is spent once the
  // search lands, so a filter that later leaves one match opens no one unasked.
  const [hit, setHit] = useState<{ id: string }>();
  if (jump && jump === q && !r.loading) {
    setJump(null);
    const target = enterTarget(r.rows, jump, r.total);
    setHit(target ? { id: target.id } : undefined);
  }
  // Each Enter is its own object, so the same person opened twice navigates twice and a re-render never does.
  const opened = useRef<object>(undefined);
  useEffect(() => {
    if (!hit || opened.current === hit) return;
    opened.current = hit;
    void navigate({ to: "/people/$id", params: { id: hit.id } });
  }, [hit, navigate]);

  // Back from a record: the same scroll position, focus on the row the user left from.
  const scroller = useRef<HTMLElement | null>(null);
  const restored = useRef(false);
  const rowCount = r.rows.length;
  useEffect(() => {
    const el = scroller.current;
    if (restored.current || !back || !rowCount || !el) return;
    // The row is focused a frame after the scroll, once the grid has seen it: focus re-applies the grid's last seen position.
    return whenRowsDrawn(el, () => {
      restored.current = true;
      el.scrollTop = back.top;
      if (back.row) requestAnimationFrame(() => {
        // A delayed arrival read must not take focus from a search the user already started.
        if (!editable(document.activeElement)) rowById(el, back.row!)?.focus();
      });
    });
  }, [back, rowCount]);
  // A new filter or order opens at its top once its rows land; until then the previous rows stay where they were.
  const topOf = useRef(key);
  useLayoutEffect(() => {
    const el = scroller.current;
    if (r.loading || topOf.current === key) return;
    topOf.current = key;
    if (!el) return;
    // The virtual list keeps its own scroll position, read only from scroll events, and re-lays out the new rows at
    // it (clamped) once their size is known: one the reader left in the same frame, or the previous rows' bottom. The
    // reset sends its scroll event at once, after the commit (React flushes none inside one) and before paint.
    queueMicrotask(() => {
      el.scrollTop = 0;
      el.dispatchEvent(new Event("scroll"));
    });
  }, [key, r.loading]);
  const scrollRef = (el: HTMLElement | null) => {
    if (el && !listened.has(el)) {
      listened.add(el);
      el.addEventListener("scroll", () => memory && (memory.top = el.scrollTop), { passive: true });
    }
    scroller.current = el;
  };

  const onRowFocus = (id: string) => remember(key, q, { entry, row: id });

  const filtered = Boolean(q || unit || ids.length || status !== "current" || review.length || inProbation || addressMissing || hiredFrom || hiredTo || empTypes.size > 0 || activeChosung || asOf);
  const customFilters = Boolean(q || unit || ids.length || !activeView(status, review) || inProbation || addressMissing || hiredFrom || hiredTo || empTypes.size > 0 || activeChosung || asOf);
  // People who share a name keep it as written: said once, and told apart by number, placement and dates.
  const sameName = q && r.rows.length > 1 && r.rows.every((e) => e.name === r.rows[0]!.name) ? r.rows.length : 0;
  return {
    contractWindow, soonDays, search, navigate, today, asOf, setAsOf, effectiveDate: asOf ?? today,
    status, review, inProbation, addressMissing, unit, ids, hired: { from: hiredFrom, to: hiredTo },
    empTypes, setEmpTypes, activeChosung, setActiveChosung,
    open, openUnit, select, selectRelated, full, expand, restore, unitTrigger, unitItems, selectedUnit,
    sort, q, exitView, setExitView, findSlot, setFindSlot, sel, setSel,
    recorded, batches, setBatches, rescinding, setRescinding, setRecorded, rescindReady,
    r, view, setFilter, find, reset, viewFilters, applyView, closePaste, bulkDone, openRecord,
    scroller, rowCount, scrollRef, onRowFocus, filtered, customFilters, sameName,
    onRowAction: (id: string) => (id === open ? openRecord(id) : (remember(key, q, { entry, row: id }), select(id))),
  };
}

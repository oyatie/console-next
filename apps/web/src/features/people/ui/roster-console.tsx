// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useEffect, useState, useSyncExternalStore, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { HeartPulse, SlidersHorizontal, Upload } from "lucide-react";
import { chunk } from "../../../lib/chunk-guard";
import { EMPLOYMENT_TYPE, label } from "../../../lib/labels";
import { focusIfLost } from "../../../lib/react/announce";
import { QueryState } from "../../../lib/react/query-state";
import { isImeKey } from "../../../lib/pure/ime";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { useManagedLogins } from "../../../reference/authz/ui/use-managed-logins";
import { entitiesRef } from "../../../reference/entity/api";
import { unitsQuery } from "../../../reference/org/api";
import { unitPath } from "../../../reference/org/present";
import { Button, ToggleButton } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Dialog } from "../../../ui/dialog";
import { EmptyState } from "../../../ui/empty-state";
import { IndexBar } from "../../../ui/index-bar/index-bar";
import { StatRow } from "../../../ui/key-value/key-value";
import { rowById } from "../../../ui/long-table/row-keys";
import { ListRecord } from "../../../ui/patterns/list-record";
import { ListSummaryFooter } from "../../../ui/patterns/list-record-parts";
import { HeldCount } from "../../../ui/widest/widest";
import { RecordBannerBand } from "../../../ui/patterns/record-banner-band";
import { WorklistSearchField } from "../../../ui/patterns/worklist-parts";
import { Receipt } from "../../../ui/receipt/receipt";
import { ReadSkeleton } from "../../../ui/skeleton/skeleton";
import { SortControl } from "../../../ui/sort-control/sort-control";
import { placesNamed, placeTree } from "../domain/places";
import { type RosterOrder } from "../domain/roster-order";
import { ExitTabs, VoidedList } from "./exit-tabs";
import { PeopleJump } from "./people-jump";
import { ConsoleColumnsBody } from "./roster-console-columns";
import { buildConsoleStatusSegments, buildStatItems, CHOSUNG, toOrderField, type EmpType } from "./roster-console-data";
import { RosterConsoleRail } from "./roster-console-rail";
import { RosterAsOfControl } from "./roster-as-of";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { RosterEmpty } from "./roster-empty";
import { RosterFirstRun } from "./roster-first-run";
import { HiredFilter, type Hired } from "./roster-hired-filter";
import { RosterIndexTotal } from "./roster-index-range";
import { narrowings } from "./narrowings";
import { RosterNarrowed } from "./roster-narrowed";
import { RosterSavedViews } from "./roster-saved-views";
import { BulkRescind, BulkSheet, RosterUnitPanel } from "./roster-actions";
import { RosterBulk } from "./roster-bulk";
import { BulkJobStrip } from "../../../reference/bulk-job/ui/bulk-job-strip";
import { CANCEL_JOBS, EXIT_JOBS, jobActive, jobsQuery } from "../../../reference/bulk-job/api";
import { useBulkComposer } from "./use-bulk-composer";
import { useSetupCancel } from "./use-setup-cancel";
import { RosterTable } from "./roster-table";
import { PREFETCH_ROWS } from "./use-roster";
import { useIdlePrefetch } from "../../../lib/react/idle-prefetch";
import { useHeldList } from "../../../lib/react/held-list";
import type { useRosterScreen } from "./use-roster-screen";
import s from "./roster.module.css";

const RosterConsolePanel = lazy(() => chunk(import("./roster-console-panel")).then(m => ({ default: m.RosterConsolePanel })));
const LoginsOfList = lazy(() => chunk(import("./logins-sheet")).then(m => ({ default: m.LoginsOfList })));
const route = getRouteApi("/app/people");

type Employee = components["schemas"]["Employee"];
const PHONE_MQ = "(max-width: 767px)";
const subscribePhone = (cb: () => void) => {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") return () => {};
  const mq = window.matchMedia(PHONE_MQ);
  mq.addEventListener("change", cb);
  return () => mq.removeEventListener("change", cb);
};
const getPhoneSnapshot = () =>
  typeof window !== "undefined" && typeof window.matchMedia === "function" ? window.matchMedia(PHONE_MQ).matches : false;
const getPhoneServerSnapshot = () => false;

export function RosterConsole({
  manage, switcher, notice, actions, tickedActions, tabs, screen,
}: {
  manage: boolean; switcher?: ReactNode; notice?: ReactNode; actions?: ReactNode; tickedActions?: ReactNode; tabs?: ReactNode; screen: ReturnType<typeof useRosterScreen>;
}) {
  const {
    contractWindow, soonDays, search, navigate, today, asOf, setAsOf, effectiveDate = today, status, review, inProbation = false, addressMissing = false, unit, ids, hired = {} as Hired,
    empTypes, setEmpTypes, activeChosung, setActiveChosung,
    open, openUnit, select, selectRelated,
    full, expand, restore, unitTrigger, unitItems, selectedUnit, sort, q, exitView, setExitView, sel, setSel,
    recorded, batches, setBatches, rescinding, setRescinding, setRecorded, rescindReady, r, view, setFilter,
    find, reset, viewFilters, applyView, closePaste, bulkDone, openRecord, scroller, scrollRef, onRowFocus, filtered, customFilters, sameName, onRowAction,
  } = screen;

  // A receipt here from the first draw came with the reader from another tab, where the control they pressed is gone: the
  // heading takes focus from here, once it is drawn, however long that took, unless they already went on elsewhere.
  const [arrived] = useState(recorded);
  useEffect(() => { if (arrived) focusIfLost("people-title"); }, [arrived]);
  const isPhone = useSyncExternalStore(subscribePhone, getPhoneSnapshot, getPhoneServerSnapshot);
  const asOfEnabled = useReleaseToggle("hr-as-of-roster");
  const [colsOpen, setColsOpen] = useState(false);
  const access = useQuery(myAccessQuery);
  const cancelOffered = useSetupCancel();
  // BulkJobStrip shares this read. Each committed batch invalidates it over the live stream.
  const cancellations = useQuery({ ...jobsQuery(CANCEL_JOBS.act), enabled: cancelOffered, retry: false });
  const cancelling = cancelOffered && !cancellations.error && cancellations.data?.items.some(jobActive);
  // A cancel followed on this visit keeps the console's rail and stats when its last batch empties the roster, so
  // nothing jumps under the reader; the next visit to an empty roster opens on the first-run panel again.
  const [followedCancel, setFollowedCancel] = useState(false);
  if (cancelling && !followedCancel) setFollowedCancel(true);
  const { peopleAccess } = route.useRouteContext();
  const handsOutLogins = useManagedLogins() === "all";
  const canUnplaced = Boolean(access.data && accessRefusal(access.data, peopleAccess.unplaced) === null);
  const entitiesQ = useQuery(entitiesRef);
  const unitsQ = useQuery(unitsQuery);
  const entities = entitiesQ.data?.items ?? [];
  const total = r.total;
  const firstOffset = (r.list.data?.pages[0] as { offset?: number } | undefined)?.offset ?? 0;
  // Continuous: the next pages are read in idle moments, so scrolling meets loaded rows (use-roster PREFETCH_ROWS);
  // not while people are picked: rows landing under a selection would change what its bar offers and move its buttons
  // under the pointer.
  const picking = sel.kind === "all" || sel.ids.size > 0;
  // A page already on its way at the pick is held back too (it would end the bar's offer of the whole filter); the
  // pages the reader asks for by scrolling to the end still join.
  const held = useHeldList(r.list, r.rows, picking);
  const displayedRows = held.rows;
  const rangeTotal = total ?? displayedRows.length;
  // The bottom bar keeps the last count until the next filter's is read; in between it would fall back to the page's general facts.
  const now = { status, rangeTotal, filterKey: r.filterKey };
  const [counted, setCounted] = useState(r.loading ? undefined : now);
  if (!r.loading && (counted?.filterKey !== now.filterKey || counted.rangeTotal !== rangeTotal)) setCounted(now);
  useBulkComposer(picking);
  const readingAhead = useIdlePrefetch(r.list, r.listRead, { loaded: r.rows.length, cap: PREFETCH_ROWS, settling: r.loading, holding: picking || Boolean(cancelling) });

  const voided = status === "EXITED" && exitView === "voided";
  // Until the jobs read answers, an empty roster may still be one this caller's cancel is emptying.
  const jobsUnread = cancelOffered && cancellations.isPending;
  const emptyFirst = !cancelling && !followedCancel && !r.loading && !r.list.error && !filtered && (r.status.totals.all ?? total) === 0 && !r.changed;
  // Until the counts answer, it may also be the roster of a company that everyone has left.
  const countsUnread = r.status.totals.all === undefined && !r.status.failed.some(Boolean);
  // An empty roster waits for those reads in the list's loading shape: the console's rail and stats and the first-run
  // panel start at different heights, so either one drawn before the other moves the page under the reader.
  const undecided = emptyFirst && (jobsUnread || countsUnread);
  const firstRun = emptyFirst && !undecided;
  const places = placeTree(entities, r.places, r.placesSeen), placesUnread = entitiesQ.isPending || r.placesUnread;
  const openPlace = (id: string) => { find("", false); setFilter({ unit: id }); };
  const chips = narrowings({ ...screen, places, hired });
  const registerMissingCount = r.review.totals.register ?? 0;
  const contractSoonCount = r.review.totals.contractSoon ?? 0;
  const probationCount = r.railCounts?.inProbation ?? 0;
  const addressMissingCount = r.railCounts?.addressMissing ?? 0;
  const rowIndexMap = new Map(displayedRows.map((row, idx) => [row.id, firstOffset + idx + 1]));
  // The foot counts gaps on the server, not in the loaded rows, so the numbers hold still while pages arrive.
  const unplacedCount = r.review.totals.unplaced ?? 0;
  const unplacedText = t("people.foot.unplacedCount", { count: unplacedCount });
  const missingText = t("people.foot.missingCount", { count: registerMissingCount });
  const empTypeCount = (code: EmpType) =>
    empTypes.size > 0 && !empTypes.has(code)
      ? 0
      : r.facets?.employment_type
        ? (r.facets.employment_type.find(item => item.value === code)?.count ?? 0)
        : displayedRows.filter(e => e.employment_type === code).length;
  const openPerson = open ? r.rows.find(e => e.id === open) : undefined;
  const order = toOrderField(sort);
  const dataHealthLabel = t("roster.head.dataHealth");
  const sortControl = (
    <SortControl
      fields={[{ id: "name", label: t("people.col.name") }, { id: "employee_number", label: t("people.col.number") }, { id: "hire_date", label: t("people.col.hired") }]}
      field={order.field}
      direction={order.direction}
      onChange={next => setFilter({ sort: (next.direction === "desc" ? `-${next.field}` : next.field) as RosterOrder })}
    />
  );
  // In the head it stays outside the list's read: kept in place when the list fails, offered only with the list it filters.
  const savedViews = <RosterSavedViews unavailable={!!r.list.error && r.list.data === undefined} filters={viewFilters} hired={!!(hired.from || hired.to)} onApply={applyView} />;
  const asOfControl = asOfEnabled && setAsOf ? <RosterAsOfControl value={asOf} onChange={setAsOf} /> : null;

  return (
    <ListRecord
      tabs={tabs}
      q={undecided ? { data: undefined, isPending: true, error: null, refetch: r.list.refetch } : r.list}
      head={{
        title: t("roster.head.title"),
        titleId: "people-title",
        actions: (
          <div className={s.consoleTools}>
            {switcher}
            {canUnplaced ? <ToggleButton size="sm" pressed={search.placement === "unplaced"} onClick={() => void navigate({ search: prev => ({ ...prev, placement: prev.placement === "unplaced" ? undefined : "unplaced", sel: undefined }), replace: true })}>{t("roster.view.unplaced")}</ToggleButton> : null}
            <Button size="sm" variant="secondary" aria-label={t("people.tools.columns")} title={t("people.tools.columns")} onClick={() => setColsOpen(true)}><SlidersHorizontal size={13} aria-hidden="true" /><bdi className={s.consoleToolLabel}>{t("people.tools.columns")}</bdi></Button>
            {manage ? <Link className={buttonClass("secondary", { size: "sm" })} to="/people/import" aria-label={t("roster.head.import")} title={t("roster.head.import")}><Upload size={13} aria-hidden="true" /><bdi className={s.consoleToolLabel}>{t("roster.head.import")}</bdi></Link> : null}
            <Link className={buttonClass("secondary", { size: "sm" })} to="/people/data-health" aria-label={dataHealthLabel} title={dataHealthLabel}><HeartPulse size={13} aria-hidden="true" /><bdi className={s.consoleToolLabel}>{dataHealthLabel}</bdi></Link>
            {actions}
          </div>
        ),
        primary: manage ? <Link className={buttonClass("primary")} to="/people/new" search={{}}>{t("people.register")}</Link> : undefined,
      }}
      find={<div className={s.consoleFind} data-list-find=""><WorklistSearchField label={t("roster.find")} value={q} onChange={text => find(text, false)} onKeyDown={e => { if (e.key === "Enter" && !isImeKey(e)) find(e.currentTarget.value); }} /><RosterNarrowed unread={Boolean(unit) && placesUnread} offers={q ? placesNamed(placeTree(entities, r.everywhere), q) : []} onPlace={openPlace} chips={chips} /></div>}
      // A phone moves the sort and saved views together to the filter bar, which comes with the read list, so the head keeps one row.
      tools={!isPhone || (Boolean(r.list.error) && !r.list.data) ? <div className={s.consoleDesktopTools}>{!isPhone ? asOfControl : null}{!isPhone ? sortControl : null}{savedViews}</div> : undefined}
      stats={!firstRun ? <StatRow phoneCols={3} label={t("people.stat.label")} items={buildStatItems({ status, review, statusTotals: r.status.totals, registerMissingCount, setFilter })} /> : undefined}
      rail={!firstRun ? <RosterConsoleRail places={placesUnread ? undefined : places} facets={r.facets} unit={unit} idsActive={ids.length > 0} empTypes={empTypes} setEmpTypes={setEmpTypes} review={review} inProbation={inProbation} addressMissing={addressMissing} registerMissingCount={registerMissingCount} addressMissingCount={addressMissingCount} probationCount={probationCount} soonDays={soonDays} contractSoonCount={contractSoonCount} activeFilterCount={chips.length} q={q} status={status} setFilter={setFilter} resetAll={reset} phoneTools={isPhone ? <>{asOfControl}{sortControl}<HiredFilter {...hired} labelled onChange={next => setFilter({ hired: next })} />{savedViews}</> : undefined} /> : undefined}
      indexBar={!voided && !firstRun ? <IndexBar label={t("people.index.label")} items={q ? [] : CHOSUNG.map(ch => ({ id: ch, label: ch }))} active={activeChosung} onSelect={setActiveChosung} range={<RosterIndexTotal key={r.filterKey} total={rangeTotal} shown={displayedRows.length > 0} />} /> : undefined}
      notes={
        <>
          {contractWindow.isError ? <QueryState q={contractWindow} inline>{() => null}</QueryState> : null}
          {status === "EXITED" ? <ExitTabs view={exitView} kept={r.status.totals.EXITED} onView={setExitView} /> : null}
          {notice ? <div className={s.notes}><bdi className="muted t-xs" role="note">{notice}</bdi></div> : null}
          {sameName > 1 ? <RecordBannerBand tone="warn"><bdi role="note">{t("roster.sameName", { count: sameName, name: r.rows[0]!.name })}</bdi></RecordBannerBand> : null}
          {recorded ? <div className={s.notes}><Receipt state="recorded" message={recorded} actions={batches.length && manage && rescindReady ? <Button variant="ghost" onClick={() => setRescinding(true)}>{t("bulk.rescind.open", { count: batches.reduce((n, b) => n + b.count, 0) })}</Button> : undefined} /></div> : null}
          <BulkJobStrip of={CANCEL_JOBS} offered={cancelOffered} />
          <BulkJobStrip of={EXIT_JOBS} offered={manage && access.data?.phase !== undefined && access.data.phase !== "SETUP"} />
          {rescinding && batches.length ? <Suspense fallback={null}><BulkRescind batches={batches} onClose={() => setRescinding(false)} onDone={n => { setRescinding(false); setBatches([]); setRecorded(t("bulk.rescind.done", { count: n })); }} /></Suspense> : null}
        </>
      }
      list={
        voided ? <VoidedList /> : firstRun ? <RosterFirstRun /> : (
          <div className={s.tableWrap}>
            <RosterTable
              consoleMode
              scope={unit}
              hiredFilter={isPhone ? undefined : <HiredFilter {...hired} onChange={next => setFilter({ hired: next })} />}
              mobileLayout="compact"
              hideCardSort
              activeRowId={open}
              sort={sort}
              onSort={nextSort => setFilter({ sort: nextSort })}
              today={effectiveDate}
              soonDays={soonDays}
              exited={status === "EXITED"}
              shown={view.shown}
              density="compact"
              label={t("people.table")}
              rows={displayedRows}
              rowIndex={(row: Employee) => rowIndexMap.get(row.id) ?? 1}
              total={total}
              hasMore={!r.loading && held.hasMore}
              loadingMore={r.list.isFetchingNextPage && !readingAhead}
              onLoadMore={held.loadMore}
              loading={r.loading || jobsUnread}
              // A running cancel may be acting on any row: none is picked meanwhile (the server refuses one it reached).
              unselectable={cancelling ? displayedRows.map(row => row.id) : undefined}
              empty={(r.list.error && !r.list.data) ? null : filtered ? <RosterEmpty q={q} narrowed={chips.length > 0} exited={status === "EXITED"} manage={manage} onReset={customFilters ? reset : undefined} onExited={() => setFilter({ status: "EXITED", review: [], inProbation: false, addressMissing: false, unit: null, hired: {} })} /> : <EmptyState title={t("people.empty.title")} reason={t("people.empty.reason")} actions={manage ? <Link className={buttonClass("primary")} to="/people/new" search={{}}>{t("people.register")}</Link> : undefined} />}
              onRowAction={onRowAction}
              onRowFocus={onRowFocus}
              rowKeys={{ onOpen: openRecord }}
              scrollRef={scrollRef}
              scrollRestorationId="people-roster"
              {...(manage && {
                selection: sel, onSelectionChange: setSel,
                countUnit: "person" as const,
                selectionActions: <><RosterBulk sel={sel} rows={displayedRows} total={total} query={r.query} onClear={setSel} setup={access.data?.phase === "SETUP"} />{tickedActions}</>,
              })}
            />
          </div>
        )
      }
      full={full}
      onFull={on => (on ? expand() : restore())}
      onSelect={select}
      onOpen={openRecord}
      record={!voided && !firstRun && open ? { id: open, label: t("people.panel"), title: openPerson?.name ?? t("people.panel.cardTitle"), openInTab: openPerson ? { href: `/people/${open}`, label: openPerson.name } : undefined, closeLabel: t("roster.panel.close"), onClose: () => select(undefined), returnFocus: () => rowById(scroller.current, open), children: <Suspense fallback={<ReadSkeleton layout="record" />}><RosterConsolePanel id={open} today={today} unitTriggerRef={unitTrigger} onOpenUnit={selectRelated} /></Suspense> } : null}
      related={!voided && !firstRun && open && openUnit ? { id: openUnit, label: t("roster.panel.unit"), title: selectedUnit?.name ?? t("roster.panel.unit"), meta: selectedUnit ? unitPath(unitItems, selectedUnit) : undefined, actions: <Link className={buttonClass("secondary", { size: "sm" })} to="/org" search={{ sel: openUnit, focus: openUnit }}>{t("roster.panel.openOrg")}</Link>, onClose: () => selectRelated(undefined), returnFocus: () => unitTrigger.current, children: <Suspense fallback={<ReadSkeleton layout="record" />}><RosterUnitPanel unitId={openUnit} units={unitsQ.data?.items ?? unitItems} /></Suspense> } : null}
      foot={
        !voided && !firstRun && displayedRows.length > 0 ? (
          <ListSummaryFooter
            key={r.filterKey}
            start={
              <>
                {(["REGULAR", "CONTRACT", "PART_TIME"] as const).map(code => <HeldCount key={code} n={empTypeCount(code)} text={t("people.foot.typeCount", { label: label(EMPLOYMENT_TYPE, code), count: empTypeCount(code) })} />)}
                {r.changed ? <Button size="sm" variant="ghost" onClick={() => void r.list.refetch()}>{t("roster.changed")}</Button> : null}
              </>
            }
            end={registerMissingCount > 0 || (canUnplaced && unplacedCount > 0) ? (
              // Each gap is counted once here, with the way to fill it: placing people, or the data check.
              <>
                {canUnplaced && unplacedCount > 0 ? <HeldCount n={unplacedCount} text={unplacedText}><Link to="/people/unplaced" search={{}}>{unplacedText}</Link></HeldCount> : null}
                {registerMissingCount > 0 ? <HeldCount n={registerMissingCount} text={missingText}><Link to="/people/data-health">{missingText}</Link></HeldCount> : null}
              </>
            ) : undefined}
          />
        ) : undefined
      }
      statusSegments={counted && !r.list.error && !firstRun ? buildConsoleStatusSegments({ ...counted, sel, openPerson, sort }) : null}
      overlays={
        <>
          <PeopleJump />
          {manage && search.bulk === "paste" ? <Suspense fallback={null}><BulkSheet source={{ paste: "" }} onClose={closePaste} onDone={bulkDone} /></Suspense> : null}
          {handsOutLogins && search.bulk === "logins" ? <Suspense fallback={null}><LoginsOfList query={r.query} total={total} onClose={closePaste} /></Suspense> : null}
          <Dialog open={colsOpen} title={t("roster.columns.title")} size="sm" onClose={() => setColsOpen(false)}>
            <ConsoleColumnsBody shown={view.shown} onChange={view.set} onClose={() => setColsOpen(false)} />
          </Dialog>
        </>
      }
    />
  );
}

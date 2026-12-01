// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useMemo, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { HeartPulse, SlidersHorizontal, Upload } from "lucide-react";
import { chunk } from "../../../lib/chunk-guard";
import { EMPLOYMENT_TYPE, label } from "../../../lib/labels";
import { read } from "../../../lib/query";
import { QueryState } from "../../../lib/react/query-state";
import { isImeKey } from "../../../lib/pure/ime";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { entitiesRef } from "../../../reference/entity/api";
import { unitsQuery } from "../../../reference/org/api";
import { unitPath } from "../../../reference/org/present";
import { Button, ToggleButton } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Dialog } from "../../../ui/dialog";
import { EmptyState } from "../../../ui/empty-state";
import { IndexBar } from "../../../ui/index-bar/index-bar";
import { Widest } from "../../../ui/widest/widest";
import { StatRow } from "../../../ui/key-value/key-value";
import { rowById } from "../../../ui/long-table/row-keys";
import { ListRecord } from "../../../ui/patterns/list-record";
import { ListSummaryFooter } from "../../../ui/patterns/list-record-parts";
import { RecordBannerBand } from "../../../ui/patterns/record-banner-band";
import { WorklistSearchField } from "../../../ui/patterns/worklist-parts";
import { Receipt } from "../../../ui/receipt/receipt";
import { ReadSkeleton } from "../../../ui/skeleton/skeleton";
import { SortControl } from "../../../ui/sort-control/sort-control";
import { fetchAllConsoleRows } from "../api/peek";
import { type RosterOrder } from "../domain/roster-order";
import { ExitTabs, VoidedList } from "./exit-tabs";
import { PeopleJump } from "./people-jump";
import { ConsoleColumnsBody } from "./roster-console-columns";
import { buildConsoleStatusSegments, buildStatItems, CHOSUNG, filterConsoleRows, toOrderField, type EmpType } from "./roster-console-data";
import { RosterConsoleRail } from "./roster-console-rail";
import { RosterEmpty } from "./roster-empty";
import { RosterFirstRun } from "./roster-first-run";
import { RosterSavedViews } from "./roster-saved-views";
import { BulkRescind, BulkSheet, RosterUnitPanel } from "./roster-actions";
import { RosterBulk } from "./roster-bulk";
import { RosterTable } from "./roster-table";
import { BULK_MAX } from "./use-roster";
import type { useRosterScreen } from "./use-roster-screen";
import s from "./roster.module.css";

const RosterConsolePanel = lazy(() => chunk(import("./roster-console-panel")).then(m => ({ default: m.RosterConsolePanel })));
const RegisterExport = lazy(() => chunk(import("./register-export")).then(m => ({ default: m.RegisterExport })));
const route = getRouteApi("/app/people");

type Employee = components["schemas"]["Employee"];
const EMPTY_EMPLOYEES: Employee[] = [];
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
  manage, scoped = false, notice, actions, tabs, screen,
}: {
  manage: boolean; scoped?: boolean; notice?: ReactNode; actions?: ReactNode; tabs?: ReactNode; screen: ReturnType<typeof useRosterScreen>;
}) {
  const {
    contractWindow, soonDays, search, navigate, today, status, review, unit, ids, open, openUnit, select, selectRelated,
    full, expand, restore, unitTrigger, unitItems, selectedUnit, sort, q, exitView, setExitView, sel, setSel,
    recorded, batch, setBatch, rescinding, setRescinding, setRecorded, rescindReady, r, view, setFilter,
    find, reset, viewFilters, applyView, closePaste, bulkDone, openRecord, scroller, scrollRef, onRowFocus, filtered, customFilters, sameName, onRowAction,
  } = screen;

  const isPhone = useSyncExternalStore(subscribePhone, getPhoneSnapshot, getPhoneServerSnapshot);
  const [colsOpen, setColsOpen] = useState(false);
  const [expandedEntities, setExpandedEntities] = useState<Set<string>>(() => new Set());
  const [empTypes, setEmpTypes] = useState<Set<EmpType>>(() => new Set());
  const [activeChosung, setActiveChosung] = useState<string | null>(null);
  const findInputRef = useRef<HTMLDivElement>(null);
  const access = useQuery(myAccessQuery);
  const { peopleAccess } = route.useRouteContext();
  const canUnplaced = Boolean(access.data && accessRefusal(access.data, peopleAccess.unplaced) === null);
  const entitiesQ = useQuery(entitiesRef);
  const unitsQ = useQuery(unitsQuery);
  const entities = entitiesQ.data?.items ?? [];
  const total = r.total;
  const hasClientFilter = empTypes.size > 0 || activeChosung !== null;
  const firstOffset = (r.list.data?.pages[0] as { offset?: number } | undefined)?.offset ?? 0;
  const needsFullRoster =
    hasClientFilter &&
    !r.loading &&
    !r.list.isError &&
    (firstOffset > 0 || Boolean(r.list.hasNextPage) || (total !== undefined && r.rows.length < total));
  const fullRoster = useQuery({
    ...read("/api/v1/employees", () => fetchAllConsoleRows(r.query), { ...r.query, scope: "console-full" }),
    enabled: needsFullRoster,
    staleTime: 30_000,
    refetchOnWindowFocus: false,
    retry: false,
  });
  const sourceRows = needsFullRoster ? (fullRoster.data ?? EMPTY_EMPLOYEES) : r.rows;
  const displayedRows = useMemo(
    () => filterConsoleRows(sourceRows, { empTypes, activeChosung }),
    [sourceRows, empTypes, activeChosung],
  );

  if (search.export === "register") {
    return (
      <Suspense fallback={<ReadSkeleton layout="form" />}>
        <RegisterExport onClose={() => void navigate({ search: prev => ({ ...prev, export: undefined }), replace: true })} />
      </Suspense>
    );
  }

  const voided = status === "EXITED" && exitView === "voided";
  const firstRun = !r.loading && !r.list.error && !filtered && (r.status.totals.all ?? total) === 0 && !r.changed;
  const clearLocalFilters = () => { setEmpTypes(new Set()); setActiveChosung(null); };
  const resetAll = () => { clearLocalFilters(); reset(); };
  const toggleEntityExpand = (id: string) => setExpandedEntities(prev => { const next = new Set(prev); if (next.has(id)) next.delete(id); else next.add(id); return next; });
  const activeFilterCount = (unit ? 1 : 0) + (ids.length > 0 ? 1 : 0) + empTypes.size + review.length + (activeChosung ? 1 : 0);
  const registerMissingCount = r.review.totals.register ?? 0;
  const contractSoonCount = r.review.totals.contractSoon ?? 0;
  const effectiveOffset = hasClientFilter ? 0 : firstOffset;
  const rowIndexMap = new Map(displayedRows.map((row, idx) => [row.id, effectiveOffset + idx + 1]));
  const rangeStart = displayedRows.length > 0 ? effectiveOffset + 1 : 0;
  const rangeEnd = displayedRows.length > 0 ? effectiveOffset + displayedRows.length : 0;
  const rangeTotal = hasClientFilter ? displayedRows.length : (total ?? displayedRows.length);
  const missingViewCount = displayedRows.filter(e => e.register_review_required || e.identity_review_required || !e.employment_type).length;
  const openPerson = open ? (sourceRows.find(e => e.id === open) ?? r.rows.find(e => e.id === open)) : undefined;
  const listQ = needsFullRoster && fullRoster.isError ? { ...r.list, error: fullRoster.error, data: undefined } : r.list;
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
  const savedViews = <RosterSavedViews unavailable={!!r.list.error && r.list.data === undefined} filters={viewFilters} onApply={filters => { clearLocalFilters(); applyView(filters); }} />;

  return (
    <ListRecord
      tabs={tabs}
      q={listQ}
      head={{
        title: t("roster.head.title"),
        titleId: "people-title",
        actions: (
          <div className={s.consoleTools}>
            {canUnplaced ? <ToggleButton size="sm" pressed={search.placement === "unplaced"} onClick={() => void navigate({ search: prev => ({ ...prev, placement: prev.placement === "unplaced" ? undefined : "unplaced", sel: undefined }), replace: true })}>{t("roster.view.unplaced")}</ToggleButton> : null}
            <Button size="sm" variant="secondary" aria-label={t("people.tools.columns")} title={t("people.tools.columns")} onClick={() => setColsOpen(true)}><SlidersHorizontal size={13} aria-hidden="true" /><bdi className={s.consoleToolLabel}>{t("people.tools.columns")}</bdi></Button>
            {manage ? <Link className={buttonClass("secondary", { size: "sm" })} to="/people/import" aria-label={t("roster.head.import")} title={t("roster.head.import")}><Upload size={13} aria-hidden="true" /><bdi className={s.consoleToolLabel}>{t("roster.head.import")}</bdi></Link> : null}
            <Link className={buttonClass("secondary", { size: "sm" })} to="/people/data-health" aria-label={dataHealthLabel} title={dataHealthLabel}><HeartPulse size={13} aria-hidden="true" /><bdi className={s.consoleToolLabel}>{dataHealthLabel}</bdi></Link>
            {actions}
          </div>
        ),
        primary: manage ? <Link className={buttonClass("primary")} to="/people/new" search={{}}>{t("people.register")}</Link> : undefined,
      }}
      find={<div ref={findInputRef} className={s.consoleFind} data-list-find=""><WorklistSearchField label={t("roster.find")} value={q} onChange={text => find(text, false)} onKeyDown={e => { if (e.key === "Enter" && !isImeKey(e)) find(e.currentTarget.value); }} /></div>}
      // A phone moves the sort and saved views together to the filter bar, which comes with the read list, so the head keeps one row.
      tools={!isPhone || (Boolean(r.list.error) && !r.list.data) ? <div className={s.consoleDesktopTools}>{!isPhone ? sortControl : null}{savedViews}</div> : undefined}
      stats={!firstRun ? <StatRow label={t("people.stat.label")} items={buildStatItems({ status, review, statusTotals: r.status.totals, registerMissingCount, setFilter })} /> : undefined}
      rail={!firstRun ? <RosterConsoleRail entities={entitiesQ.isPending ? undefined : entities} facets={r.facets} unit={unit} idsActive={ids.length > 0} expandedEntities={expandedEntities} toggleEntityExpand={toggleEntityExpand} empTypes={empTypes} setEmpTypes={setEmpTypes} review={review} registerMissingCount={registerMissingCount} soonDays={soonDays} contractSoonCount={contractSoonCount} activeFilterCount={activeFilterCount} q={q} status={status} setFilter={setFilter} resetAll={resetAll} phoneTools={isPhone ? <>{sortControl}{savedViews}</> : undefined} /> : undefined}
      indexBar={!voided && !firstRun ? <IndexBar label={t("people.index.label")} items={CHOSUNG.map(ch => ({ id: ch, label: ch }))} active={activeChosung} onSelect={setActiveChosung} range={displayedRows.length > 0 ? <Widest align="end" widest={t("people.index.range", { start: rangeTotal, end: rangeTotal, total: rangeTotal })}>{t("people.index.range", { start: rangeStart, end: rangeEnd, total: rangeTotal })}</Widest> : undefined} prev={{ label: t("people.index.prev"), disabled: hasClientFilter || firstOffset <= 0, onPress: () => scroller.current?.scrollBy({ top: -400, behavior: "smooth" }) }} next={{ label: t("people.index.next"), disabled: hasClientFilter || !r.list.hasNextPage, onPress: () => { if (r.list.hasNextPage && !r.list.isFetchingNextPage) void r.list.fetchNextPage(); } }} /> : undefined}
      notes={
        <>
          {contractWindow.isError ? <QueryState q={contractWindow} inline>{() => null}</QueryState> : null}
          {status === "EXITED" ? <ExitTabs view={exitView} kept={r.status.totals.EXITED} onView={setExitView} /> : null}
          {notice || scoped ? <div className={s.notes}><bdi className="muted t-xs" role={notice ? "note" : undefined}>{notice}{notice && scoped ? " " : null}{scoped ? t("roster.scope.branches") : null}</bdi></div> : null}
          {sameName > 1 ? <RecordBannerBand tone="warn"><bdi role="note">{t("roster.sameName", { count: sameName, name: r.rows[0]!.name })}</bdi></RecordBannerBand> : null}
          {recorded ? <div className={s.notes}><Receipt state="recorded" message={recorded} actions={batch && manage && rescindReady ? <Button variant="ghost" onClick={() => setRescinding(true)}>{t("bulk.rescind.open", { count: batch.count })}</Button> : undefined} /></div> : null}
          {rescinding && batch ? <Suspense fallback={null}><BulkRescind batchId={batch.id} count={batch.count} onClose={() => setRescinding(false)} onDone={n => { setRescinding(false); setBatch(null); setRecorded(t("bulk.rescind.done", { count: n })); }} /></Suspense> : null}
        </>
      }
      list={
        voided ? <VoidedList /> : firstRun ? <RosterFirstRun /> : (
          <div className={s.tableWrap}>
            <RosterTable
              consoleMode
              mobileLayout="compact"
              hideCardSort
              activeRowId={open}
              sort={sort}
              onSort={nextSort => setFilter({ sort: nextSort })}
              today={today}
              soonDays={soonDays}
              exited={status === "EXITED"}
              shown={view.shown}
              density="compact"
              label={t("people.table")}
              rows={displayedRows}
              rowIndex={(row: Employee) => rowIndexMap.get(row.id) ?? 1}
              total={hasClientFilter ? displayedRows.length : total}
              hasMore={!hasClientFilter && !r.loading && r.list.hasNextPage}
              loadingMore={r.list.isFetchingNextPage}
              onLoadMore={() => void (r.list.hasNextPage && !r.list.isFetchingNextPage && r.list.fetchNextPage())}
              loading={r.loading || (needsFullRoster && fullRoster.isPending)}
              empty={(r.list.error && !r.list.data) || (needsFullRoster && fullRoster.isPending) ? null : (filtered || hasClientFilter) ? <RosterEmpty q={q} narrowed={Boolean(unit || status !== "current" || review.length || hasClientFilter)} exited={status === "EXITED"} manage={manage} onReset={customFilters || hasClientFilter ? resetAll : undefined} onExited={() => setFilter({ status: "EXITED", review: [], unit: null })} /> : <EmptyState title={t("people.empty.title")} reason={t("people.empty.reason")} actions={manage ? <Link className={buttonClass("primary")} to="/people/new" search={{}}>{t("people.register")}</Link> : undefined} />}
              onRowAction={onRowAction}
              onRowFocus={onRowFocus}
              rowKeys={{ onOpen: openRecord }}
              scrollRef={scrollRef}
              scrollRestorationId="people-roster"
              {...(manage && {
                selection: sel, onSelectionChange: setSel,
                selectAllLimit: { max: BULK_MAX, reason: t("roster.selectAll.tooMany", { total }), remedy: t("roster.selectAll.remedy", { max: BULK_MAX }) },
                countUnit: "person" as const,
                selectionActions: <RosterBulk sel={sel} rows={displayedRows} total={total} query={r.query} onClear={setSel} onDone={bulkDone} />,
              })}
            />
          </div>
        )
      }
      full={full}
      onFull={on => (on ? expand() : restore())}
      onSelect={select}
      onOpen={openRecord}
      onFind={() => findInputRef.current?.querySelector("input")?.focus()}
      record={!voided && !firstRun && open ? { id: open, label: t("people.panel"), title: openPerson?.name ?? t("people.panel.cardTitle"), openInTab: openPerson ? { href: `/people/${open}`, label: openPerson.name } : undefined, closeLabel: t("roster.panel.close"), onClose: () => select(undefined), returnFocus: () => rowById(scroller.current, open), children: <Suspense fallback={<ReadSkeleton layout="record" />}><RosterConsolePanel id={open} today={today} unitTriggerRef={unitTrigger} onOpenUnit={selectRelated} /></Suspense> } : null}
      related={!voided && !firstRun && open && openUnit ? { id: openUnit, label: t("roster.panel.unit"), title: selectedUnit?.name ?? t("roster.panel.unit"), meta: selectedUnit ? unitPath(unitItems, selectedUnit) : undefined, actions: <Link className={buttonClass("secondary", { size: "sm" })} to="/org" search={{ sel: openUnit, focus: openUnit }}>{t("roster.panel.openOrg")}</Link>, onClose: () => selectRelated(undefined), returnFocus: () => unitTrigger.current, children: <Suspense fallback={<ReadSkeleton layout="record" />}><RosterUnitPanel unitId={openUnit} units={unitsQ.data?.items ?? unitItems} /></Suspense> } : null}
      foot={
        !voided && !firstRun && displayedRows.length > 0 ? (
          <ListSummaryFooter
            start={
              <>
                <bdi>{t("people.foot.typeCount", { label: label(EMPLOYMENT_TYPE, "REGULAR"), count: displayedRows.filter(e => e.employment_type === "REGULAR").length })}</bdi>
                <bdi>{t("people.foot.typeCount", { label: label(EMPLOYMENT_TYPE, "CONTRACT"), count: displayedRows.filter(e => e.employment_type === "CONTRACT").length })}</bdi>
                <bdi>{t("people.foot.typeCount", { label: label(EMPLOYMENT_TYPE, "PART_TIME"), count: displayedRows.filter(e => e.employment_type === "PART_TIME").length })}</bdi>
                {r.changed ? <Button size="sm" variant="ghost" onClick={() => void r.list.refetch()}>{t("roster.changed")}</Button> : null}
              </>
            }
            end={missingViewCount > 0 ? <Widest align="end" widest={t("people.foot.missingCount", { count: rangeTotal })}>{t("people.foot.missingCount", { count: missingViewCount })}</Widest> : undefined}
          />
        ) : undefined
      }
      statusSegments={!r.loading && !r.list.error && !firstRun ? buildConsoleStatusSegments({ status, rangeTotal, displayedCount: displayedRows.length, rangeStart, rangeEnd, sel, openPerson, sort }) : null}
      overlays={
        <>
          <PeopleJump />
          {manage && search.bulk === "paste" ? <Suspense fallback={null}><BulkSheet source={{ paste: "" }} onClose={closePaste} onDone={bulkDone} /></Suspense> : null}
          <Dialog open={colsOpen} title={t("roster.columns.title")} size="sm" onClose={() => setColsOpen(false)}>
            <ConsoleColumnsBody shown={view.shown} onChange={view.set} onClose={() => setColsOpen(false)} />
          </Dialog>
        </>
      }
    />
  );
}

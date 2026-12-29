import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { keepPreviousData, useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { chunk } from "../../../lib/chunk-guard";
import { useFreshOnArrival } from "../../../lib/react/arrival";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { useNarrow } from "../../../ui/dock-sheet/use-narrow";
import { EmptyState } from "../../../ui/empty-state";
import { at, rectIn, rectSize, type Range } from "../../../ui/sheet-grid/range";
import { monthGridPages, personMonthQuery, type GridRow, type SaveReceipt } from "../api";
import { shiftMonth } from "../domain/month";
import { cellFacts, cellKey, cellOn, dayState, draftState, fillSchedule, splitKey, undecided } from "../domain/grid";
import { suggestFix } from "../domain/grammar";
import { closed, pageState } from "../domain/month-state";
import { adjustedText, clockDifferenceText, dayPaneHead, fillText, monthText, refusalText, useDeclaredHours, type DayDockMode } from "../present";
import { DayDock, Frame, parts, SaveDock } from "./attendance-parts";
import { Ahead, part } from "../../../lib/react/part";
import { FirstSchedule } from "./first-schedule";
import { useKeepRecords, type KeepDay } from "./keep-records";
import { BarLine, ClosedDaysLine } from "./month-bar";
import { MonthConsoleView } from "./month-console-view";
import { clockDifferenceFilter, extractOpenIssues, filterMonthRows, recordsToKeep, summarizeMonth, type MonthFilter, type OpenIssueRow } from "../domain/month-console-summary";
import type { GridAct } from "./month-grid-view";
import { MonthStateBanner } from "./month-state-banner";
import { OvertimePress } from "./overtime-press";
import { useShownMonth } from "./use-shown-period";
import type { AssignTarget } from "./assign-sheet";
import { useDrafts } from "./use-drafts";
import { useOnline } from "../../../lib/react/use-online";
import { queryView } from "../../../lib/react/query-view";
import { useAttendanceRights } from "./use-attendance-rights";
import { useOvertimePress } from "./use-overtime-press";
import { usePlanKinds } from "./use-plan-kinds";

const UndoBatchSheet = part(() => import("./undo-batch-sheet").then((m) => m.UndoBatchSheet));
const ahead = [...parts, UndoBatchSheet.ahead];
const PersonScheduleSheet = lazy(() => chunk(import("./person-schedule-sheet")).then((m) => ({ default: m.PersonScheduleSheet })));
const route = getRouteApi("/app/attendance");
const CAP = 10_000;
type Dock = { kind: "save" } | { kind: "day"; employeeId: string; date: string; own: boolean } | null;
const daysOf = (m: string) => Array.from({ length: new Date(Date.UTC(Number(m.slice(0, 4)), Number(m.slice(5, 7)), 0)).getUTCDate() }, (_, i) => `${m}-${String(i + 1).padStart(2, "0")}`);

/**
 * month timesheet (A3-grid, the default tab): people × days of one scope and month. Drafts stay in this tab until saved in
 * one transaction with one evidence (the save sheet, docked). The bar under the table names a refused draft and offers the
 * one likely fix, counts the cells selected, and undoes a saved batch until its month closes; nothing that comes or goes
 * while somebody works stands above the table.
 */
export function MonthTab() {
  const search = route.useSearch();
  const navigate = route.useNavigate();
  const month = useShownMonth();
  // Keep hook indices 0..5 stable for unit-test mocks.
  // A link may name a person's days: they open selected, with the grid ready for a key.
  const asked = search.row && search.from && search.to ? { anchor: { row: search.row, col: search.from }, focus: { row: search.row, col: search.to } } : null;
  const [range, setRange] = useState<Range | null>(asked);
  const [dock, setDock] = useState<Dock>(null);
  const [note, setNote] = useState<string | null>(null);
  const [receipt, setReceipt] = useState<SaveReceipt | null>(null);
  const [undo, setUndo] = useState(false);
  const table = useRef<HTMLElement>(null);
  const [assign, setAssign] = useState<AssignTarget | null>(null);
  const [filter, setFilter] = useState<MonthFilter>("all");
  const [dayMode, setDayMode] = useState<DayDockMode>("view");
  const [kept, setKept] = useState<readonly KeepDay[] | null>(null);
  const entityId = search.kind === "LEGAL_ENTITY" ? search.id : undefined;
  const gridRead = monthGridPages(month, search.wp, search.unit, entityId);
  // A month a command changed since it was read (a schedule just assigned) is drawn once re-read, not swapped under
  // input; stepped onto, the month on screen stays until then.
  const grid = useFreshOnArrival(useInfiniteQuery({ ...gridRead, placeholderData: keepPreviousData }), gridRead, true);
  const firstPage = grid.data?.pages[0];
  // The month on screen stays whole: its rows under its own days, its drafts and its labels. The stepper and the next
  // step follow the month asked for.
  const shown = grid.isPlaceholderData ? firstPage?.month ?? month : month;
  // Under a stepper or scope that names another read, the rows on screen are shown, never edited or saved, until it lands.
  const held = grid.isPlaceholderData;
  const days = useMemo(() => daysOf(shown), [shown]);
  const loaded: GridRow[] = useMemo(() => grid.data?.pages.flatMap((p) => p.rows) ?? [], [grid.data]);
  const total = firstPage?.people_total ?? 0;
  // A count of days clocked after the close is over everybody, so its days are read from the server, not from the pages loaded.
  const lateFilter = clockDifferenceFilter(filter);
  const late = useInfiniteQuery({ ...monthGridPages(month, search.wp, search.unit, entityId, lateFilter ?? "owed"), enabled: !!lateFilter });
  const lateRows = useMemo(() => (held ? undefined : late.data?.pages.flatMap((p) => p.rows)), [held, late.data]);
  // Drafts typed under that filter keep the name and plan of a person on a page not loaded yet. Once the filter is off
  // it is an older read than the pages: what the month is now, and who is on them, comes from `loaded`.
  const rows: GridRow[] = useMemo(() => {
    const known = new Set(loaded.map((r) => r.employee_id));
    return [...loaded, ...(lateRows ?? []).filter((r) => !known.has(r.employee_id))];
  }, [loaded, lateRows]);
  const workPatternSummary = firstPage?.work_pattern_summary ?? null;
  const serverSummary = firstPage?.summary;
  const monthState = useMemo(() => pageState((lateFilter ? rows : loaded).flatMap((r) => r.cells.map((c) => c.month_state ?? r.month_state))), [lateFilter, rows, loaded]);
  const store = useDrafts(`${shown}:${entityId ?? ""}:${search.wp ?? ""}:${search.unit ?? ""}`, rows);
  const online = useOnline();
  const declaredHours = useDeclaredHours();
  const narrow = useNarrow();
  const { schedules, writes } = useAttendanceRights();
  const go = (patch: Record<string, unknown>) => void navigate({ search: (x) => ({ ...x, ...patch }) });

  const [arriving, setArriving] = useState(asked !== null);
  const [linked] = useState(range);
  const theirRow = asked?.focus.col.slice(0, 7) === shown ? loaded.find((r) => r.employee_id === asked.focus.row) : undefined;
  const waiting = arriving && !theirRow && !held && grid.isSuccess && asked?.focus.col.slice(0, 7) === month;
  // One read of the person says whether they are here at all, before the pages are gone through for their row.
  // shortcut: 100 people a page; let the month read start at a person once companies of thousands come here often.
  const theirs = useQuery({ ...personMonthQuery(asked?.focus.row ?? "", month), enabled: waiting && grid.hasNextPage, retry: false });
  const absent = waiting && (!grid.hasNextPage || ["not-found", "denied"].includes(queryView(theirs)));
  const looking = waiting && !absent && theirs.isFetched && !grid.isFetchingNextPage && !grid.isFetchNextPageError;
  const { fetchNextPage } = grid;
  useEffect(() => {
    if (looking) void fetchNextPage();
  }, [looking, fetchNextPage]);

  const drafts = Object.entries(store.drafts);
  const kindOf = usePlanKinds(rows);
  const bad = drafts.filter(([k, d]) => !draftState(d, kindOf(k), declaredHours).ok);
  const filteredRows = useMemo(() => filterMonthRows((lateFilter ? lateRows : loaded) ?? loaded, filter), [loaded, lateRows, lateFilter, filter]);
  const rect = rectIn(range, { rows: filteredRows.map((r) => r.employee_id), cols: days });
  const size = rectSize(rect);
  const picked = rect ? filteredRows.slice(rect.top, rect.bottom + 1) : [];
  const dates = rect ? days.slice(rect.left, rect.right + 1) : [];
  const toTable = () => table.current?.focus();
  const press = useOvertimePress(toTable);
  const toKeep = held || !writes ? [] : recordsToKeep(picked, dates);
  const keep = useKeepRecords(toKeep, { onPress: toTable, onDone: setKept });
  const keptUndo = useKeepRecords(kept ?? [], { undo: true, onPress: toTable, onDone: () => setKept(null) });
  const open = held ? [] : picked.flatMap((r) => dates.flatMap((d) => {
    const cell = cellOn(r, d);
    return undecided(r.employee_id, d, cell?.entry_id, cell?.unrecognised, r.own || closed(dayState(r, d)));
  }));
  const them = picked.length === 1 ? picked[0] : undefined;
  const theirState = them && pageState(dates.filter((d) => cellOn(them, d)).map((d) => dayState(them, d)));
  const theirDays = theirRow && { row: theirRow.employee_id, from: search.from!, to: search.to! };
  // Pressed under the table, a button gives the keys back to it.
  const takeFix = (key: string, value: string) => (store.put(key, { ...store.drafts[key]!, value }), table.current?.focus());
  const asScheduled = () => {
    if (held) return setNote(t("attendanceRecords.grid.held"));
    const done = fillSchedule(picked.flatMap((r) => dates.map((d) => cellFacts(cellKey(r.employee_id, d), r, closed(dayState(r, d))))), store.drafts);
    store.set(done.drafts);
    setNote(fillText(done));
  };
  const focusKey = range ? cellKey(range.focus.row, range.focus.col) : null;
  const focusDraft = focusKey ? store.drafts[focusKey] : undefined;
  const focusState = focusDraft ? draftState(focusDraft, kindOf(focusKey!), declaredHours) : null;
  const fix = focusDraft && focusState && !focusState.ok ? suggestFix(focusDraft.value) : null;
  const openDayDock = (employeeId: string, date: string, own: boolean) => {
    setDayMode("view");
    setDock({ kind: "day", employeeId, date, own });
  };
  const openSave = () => (held ? setNote(t("attendanceRecords.grid.held")) : setDock({ kind: "save" }));
  const closeDock = () => {
    setDayMode("view");
    setDock(null);
  };
  const act = (a: GridAct) => {
    if (a.kind === "save") openSave();
    else if (a.kind === "fill") asScheduled();
    else if (a.kind === "month") go({ month: shiftMonth(month, a.step), date: undefined });
    else if (a.kind === "note") setNote(a.message);
    else if (a.kind === "assign") setAssign({ kind: "PERSON", id: a.row.employee_id, name: a.row.name });
    else openDayDock(a.row.employee_id, days[a.day]!, a.row.own);
  };
  const focusCell = (key: string) => {
    const { employee_id, work_date } = splitKey(key);
    setRange(at(employee_id, work_date));
  };
  const saving = dock?.kind === "save" && drafts.length > 0 && !held;
  const empty = grid.isSuccess && firstPage !== undefined && total === 0;

  const summary = useMemo(() => {
    const local = summarizeMonth(loaded, total, days);
    if (!serverSummary) return local;
    return {
      ...local,
      scheduledDays: serverSummary.scheduled_days,
      weekdayHolidays: serverSummary.weekday_holidays,
      recognisedMinutes: serverSummary.recognised_minutes,
      outsideMinutes: serverSummary.outside_minutes,
      unapprovedMinutes: serverSummary.unapproved_minutes,
      ...(serverSummary.scheduled_minutes !== undefined
        ? {
            hasPlannedVsActual: true,
            scheduledMinutes: serverSummary.scheduled_minutes,
            actualWorkedMinutes: serverSummary.recognised_minutes,
            overtimeMinutes: serverSummary.overtime_minutes ?? local.overtimeMinutes,
            nightMinutes: serverSummary.night_minutes ?? local.nightMinutes,
            holidayMinutes: serverSummary.holiday_minutes ?? local.holidayMinutes,
            varianceMinutes: serverSummary.variance_minutes ?? local.varianceMinutes,
          }
        : {}),
      blockingCount: serverSummary.blocking_count,
      decisionCount: serverSummary.decision_count,
      overtimePeopleCount: serverSummary.overtime_people_count,
      // Keep filterMonthRows(..., "issues") parity when rows include LATE/ABSENT info marks.
      issuePeopleCount: Math.max(serverSummary.issue_people_count, local.issuePeopleCount),
    };
  }, [loaded, total, days, serverSummary]);
  const openIssues = useMemo(() => extractOpenIssues(loaded), [loaded]);
  const lateDays = useMemo(() => (lateFilter ? { label: clockDifferenceText(lateFilter), days: extractOpenIssues(filteredRows, lateFilter) } : undefined), [filteredRows, lateFilter]);
  // Kept the same from one drawing to the next, so that a key in the table does not draw a long list of exceptions again.
  const openIssue = useCallback((item: OpenIssueRow) => {
    setRange(at(item.employeeId, item.date));
    setDayMode("view");
    setDock({ kind: "day", employeeId: item.employeeId, date: item.date, own: item.own });
  }, [setRange, setDayMode, setDock]);
  const select = (r: Range) => {
    setNote(null);
    setRange(r);
    // An open day panel shows the square the person is on, unless they have begun a form in it.
    const row = dock?.kind === "day" && dayMode === "view" && rows.find((x) => x.employee_id === r.focus.row);
    if (row) setDock({ kind: "day", employeeId: r.focus.row, date: r.focus.col, own: row.own });
  };

  const notes = (
    <>
      {schedules && rows.length > 0 && rows.every((r) => r.cells.every((c) => c.plan_kind === "NO_SCHEDULE")) && <FirstSchedule month={shown} onDone={setNote} />}
      <MonthStateBanner state={monthState} month={shown} days={theirDays} summary={serverSummary} onFilter={setFilter} />
      <CommandError error={press.error ?? keep.error ?? keptUndo.error ?? late.error} own={refusalText} />
    </>
  );
  const said = [
    focusDraft && focusState && !focusState.ok && (
      <BarLine key="refused" tone="danger" action={fix ? <Button size="sm" onClick={() => takeFix(focusKey!, fix)}>{t("attendanceRecords.fix.use", { value: fix })}</Button> : undefined}>
        {[t("attendanceRecords.status.refused", { value: focusDraft.value }), refusalText(focusState.code)].filter(Boolean).join(" ")}
      </BarLine>
    ),
    press.told && (
      <BarLine key="press" action={press.told.action && <Button size="sm" onClick={press.told.action.onPress}>{press.told.action.label}</Button>}>{press.told.text}</BarLine>
    ),
    note && <BarLine key="note">{note}</BarLine>,
    absent && <BarLine key="absent">{t("attendanceRecords.scope.personUnavailable")}</BarLine>,
    theirState?.state === "CLOSED" && monthState.state !== "CLOSED" && <ClosedDaysLine key="closed" state={theirState} month={shown} days={theirDays} />,
    (size.cells > 1 || (rect && range === linked) || (press.may && open.length > 0) || toKeep.length > 0) && (
      <BarLine
        key="selection"
        action={<>
          {writes && picked.some((r) => !r.own && dates.some((d) => !closed(dayState(r, d)))) && <Button size="sm" onClick={() => (asScheduled(), table.current?.focus())}>{t("attendanceRecords.rail.asScheduled")}</Button>}
          <OvertimePress press={press} days={open} size="sm" />
          {keep.button}
        </>}
      >
        {t(size.cells > CAP ? "attendanceRecords.selection.over" : "attendanceRecords.selection.count", { people: size.people, days: size.days, cells: size.cells })}
      </BarLine>
    ),
    kept && <BarLine key="kept" action={keptUndo.button}>{t("attendanceClose.keep.done", { count: kept.length })}</BarLine>,
    receipt && (
      <BarLine key="receipt" action={<Button size="sm" onClick={() => setUndo(true)}>{t("attendanceRecords.receipt.undo")}</Button>}>
        {[t("attendanceRecords.receipt.saved", { saved: receipt.saved, opens: receipt.opens.blocking + receipt.opens.decision }), ...adjustedText(receipt.adjusted, (id) => rows.find((r) => r.employee_id === id)?.name)].join(" · ")}
      </BarLine>
    ),
    !online && <BarLine key="offline">{t("attendanceRecords.offline")}</BarLine>,
    store.problem && <BarLine key="problem">{t(`attendanceRecords.drafts.${store.problem}`)}</BarLine>,
  ].filter(Boolean);

  const emptyBlock = search.wp || search.unit || entityId ? (
    <EmptyState
      title={t("attendanceRecords.empty.filteredTitle")}
      reason={t("attendanceRecords.empty.filteredReason")}
      actions={
        <Button onClick={() => go({ wp: undefined, unit: undefined, ...(entityId ? { kind: undefined, id: undefined } : {}) })}>
          {t("attendanceRecords.empty.clear")}
        </Button>
      }
    />
  ) : (
    <EmptyState title={t("attendanceRecords.empty.title")} reason={t("attendanceRecords.empty.reason")} actions={schedules && <Link to="/attendance" search={{ tab: "schedule" }} className={buttonClass("primary")}>{t("attendanceRecords.empty.toSchedule")}</Link>} />
  );
  // While a month is kept on screen, the next page belongs to the month still being read.
  const paged = lateFilter
    ? { read: late, shown: lateRows?.length ?? 0, total: late.data?.pages[0]?.people_total ?? filteredRows.length }
    : { read: grid, shown: loaded.length, total };
  const moreButton = paged.read.hasNextPage && !held ? (
    <Button onClick={() => void paged.read.fetchNextPage()} disabled={paged.read.isFetchingNextPage}>{t("attendanceRecords.more", { shown: paged.shown, total: paged.total })}</Button>
  ) : null;
  const overlays = (
    <>
      <Ahead of={ahead} />
      {narrow && saving && (
        <SaveDock key={store.scope} drafts={store.drafts} rows={rows} kindOf={kindOf} month={shown} onClose={closeDock} onFocusCell={focusCell} onSaved={(r, settled) => (store.saved(settled), closeDock(), setReceipt(r))} />
      )}
      {undo && receipt && <UndoBatchSheet frame={<Frame variant="sheet" title={t("attendanceRecords.undo.title")} foot={t("attendanceRecords.undo.consequence", { count: receipt.saved, month: monthText(month) })} onClose={() => setUndo(false)} />} batchId={receipt.batch_id} saved={receipt.saved} month={month} onClose={() => setUndo(false)} onDone={(m) => (setUndo(false), setReceipt(null), setNote(m))} />}
      {assign && <Suspense fallback={null}><PersonScheduleSheet target={assign} onClose={() => setAssign(null)} onAssigned={(message) => (setAssign(null), setNote(message))} /></Suspense>}
    </>
  );

  const dockRow = dock?.kind === "day" ? rows.find((r) => r.employee_id === dock.employeeId) : undefined;
  const record = !narrow && saving
    ? {
        id: "save",
        label: t("attendanceRecords.save.title", { count: drafts.length }),
        title: t("attendanceRecords.save.title", { count: drafts.length }),
        meta: monthText(shown),
        onClose: closeDock,
        takesFocus: true,
        returnFocus: () => table.current,
        children: <SaveDock key={store.scope} variant="pane" drafts={store.drafts} rows={rows} kindOf={kindOf} month={shown} onClose={closeDock} onFocusCell={(key) => (focusCell(key), table.current?.focus({ preventScroll: true }))} onSaved={(r, settled) => (store.saved(settled), closeDock(), setReceipt(r))} />,
      }
    : dock?.kind === "day"
      ? {
          id: `day:${dock.employeeId}:${dock.date}`,
          ...dayPaneHead(dayMode, dock.date, dockRow),
          onClose: closeDock,
          children: <DayDock variant="pane" employeeId={dock.employeeId} date={dock.date} own={dock.own} mode={dayMode} onModeChange={setDayMode} onClose={closeDock} onRewrite={closeDock} onDone={(m) => (closeDock(), setNote(m))} />,
        }
      : null;

  return (
    <MonthConsoleView
      grid={grid}
      month={month}
      wp={search.wp}
      entityId={entityId}
      empty={empty}
      rows={rows}
      filteredRows={filteredRows}
      total={paged.total}
      days={days}
      monthState={monthState}
      filter={filter}
      onFilter={setFilter}
      late={lateDays}
      summary={summary}
      workPatternSummary={workPatternSummary}
      openIssues={openIssues}
      draftCount={drafts.length}
      refusedDraftCount={bad.length}
      online={online}
      saveOpen={dock?.kind === "save"}
      onOpenSave={openSave}
      onGo={go}
      onInspectIssue={openIssue}
      store={store}
      held={held}
      range={range}
      tableRef={table}
      onArrived={arriving ? () => setArriving(false) : undefined}
      onRange={select}
      act={act}
      notes={notes}
      said={said}
      emptyBlock={emptyBlock}
      moreButton={moreButton}
      selectedDayKey={dock?.kind === "day" ? `${dock.employeeId}|${dock.date}` : undefined}
      record={record}
      overlays={overlays}
    />
  );
}

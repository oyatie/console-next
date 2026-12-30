// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { chunk } from "../../../lib/chunk-guard";
import { useCommand } from "../../../lib/react/command";
import { useAttendanceBranch } from "./use-attendance-branch";
import { useAttendanceRights } from "./use-attendance-rights";
import { useIsDesktop } from "../../../lib/react/use-desktop";
import { Chip } from "../../../ui/chip";
import { KeyValue, StatRow } from "../../../ui/key-value/key-value";
import { LongTable, type LongColumn } from "../../../ui/long-table/long-table";
import { ListRecord } from "../../../ui/patterns/list-record";
import { RecordIdentityBar, RecordPaneSection } from "../../../ui/patterns/list-record-parts";
import { closesQuery, preflightClose, type AttendanceMonthCloseItem, type ClosePreflight } from "../api";
import { AttendanceTabNav } from "./attendance-head";
import { useAttendancePhaseLine } from "./use-attendance-phase-line";
import { closeCheckLabel, monthText } from "../present";
import { CloseConsoleActions } from "./close-console-actions";
import { PeriodStepper } from "./period-stepper";
import { ScopePicker } from "./scope-picker";
import { useShownMonth } from "./use-shown-period";
import { useMayLock } from "./use-may-lock";
import s from "./attendance-console.module.css";

const CloseConfirmSheet = lazy(() => chunk(import("./close-console-sheets")).then((m) => ({ default: m.CloseConfirmSheet })));

const route = getRouteApi("/app/attendance");

export function CloseConsoleView() {
  const search = route.useSearch();
  const month = useShownMonth();
  const { whole } = useAttendanceRights();
  const scope = useAttendanceBranch(search.wp, true, !whole);
  return <CloseBoard key={JSON.stringify([month, search.wp, scope.branch])} month={month} scope={scope} />;
}

// A change of month or workplace retires the selection, preflight and any pending confirmation together.
function CloseBoard({ month, scope }: { month: string; scope: ReturnType<typeof useAttendanceBranch> }) {
  const isDesktop = useIsDesktop();
  const navigate = route.useNavigate();
  const board = useQuery({ ...closesQuery(month, scope.branch), enabled: scope.enabled });
  const [selectedScope, setSelectedScope] = useState<string>();
  const [dismissedAuto, setDismissedAuto] = useState(false);
  const go = (patch: Record<string, unknown>) => void navigate({ search: prev => ({ ...prev, ...patch }) });
  const combined = scope.read(board);
  const items = scope.enabled && !combined.error && !combined.isPlaceholderData && board.data?.month === month
    ? board.data.items : [];
  // A closed organization receipt covers any workplace. An open organization row never does.
  const filtered = scope.branch ? items.filter(row =>
    row.branch_scope === scope.branch || (row.branch_scope === "org" && row.closed)) : items;
  const workplaceItems = filtered.filter(row => row.branch_scope !== "org");
  const displayItems = workplaceItems.length > 0 ? workplaceItems : filtered;
  const placeName = (id: string) => id === "org"
    ? t("attendanceRecords.scope.allUnknown")
    : scope.name(id) ?? t("attendance.close.unavailable");
  const effectiveSelectedScope = selectedScope ?? (isDesktop && !dismissedAuto ? displayItems[0]?.branch_scope : undefined);
  const selectedRow = displayItems.find(r => r.branch_scope === effectiveSelectedScope);
  const unavailable = scope.unavailable || (items.length > 0 && filtered.length === 0);

  // A column of links nobody but a period lock manager can open says nothing to the others.
  const mayLock = useMayLock();
  const hasLocks = mayLock && displayItems.some(row => row.close?.period_lock_id);
  const closedCount = displayItems.filter(r => r.closed).length;
  const openCount = displayItems.length - closedCount;
  const totalOpenExceptions = displayItems.reduce((sum, r) => sum + r.open_exceptions, 0);
  const totalPendingLeave = displayItems.reduce((sum, r) => sum + r.pending_leave, 0);

  const phaseLine = useAttendancePhaseLine();
  return (
    <ListRecord
      q={combined}
      tabs={<AttendanceTabNav tab="close" />}
      head={{
        title: t("attendance.title"),
        titleId: "attendance-close-title",
        meta: phaseLine,
      }}
      filters={
        <div className={s.filterPair}>
          <PeriodStepper unit="month" variant="boxed" value={month} onChange={nextMonth => go({ month: nextMonth, date: undefined })} />
          <ScopePicker compact value={scope.picker} onChange={wp => go({ wp, unit: undefined })} />
        </div>
      }
      stats={
        displayItems.length > 0 ? (
          <StatRow
            label={t("attendance.tab.close")}
            items={[
              { key: "total", label: t("attendance.close.stat.total"), value: displayItems.length },
              { key: "closed", label: t("attendance.close.stat.closed"), value: closedCount },
              { key: "open", label: t("attendance.close.stat.open"), value: openCount, tone: openCount > 0 ? "warn" : undefined },
              { key: "issues", label: t("attendance.tab.issues"), value: totalOpenExceptions, tone: totalOpenExceptions > 0 ? "danger" : undefined },
              { key: "leave", label: t("attendance.close.pendingLeave"), value: totalPendingLeave },
            ]}
          />
        ) : undefined
      }
      list={
        <div className={s.tableWrap}>
          <LongTable<AttendanceMonthCloseItem>
            label={t("attendance.tab.close")}
            rows={displayItems}
            rowId={row => row.branch_scope}
            hasMore={false}
            onLoadMore={() => {}}
            density="compact"
            mobileLayout="cards"
            activeRowId={selectedRow?.branch_scope}
            onRowAction={id => {
              setDismissedAuto(false);
              setSelectedScope(id);
            }}
            empty={t(unavailable ? "attendanceRecords.scope.unavailable" : "attendance.close.empty")}
            columns={[
              { id: "place", header: t("attendance.col.workplace"), card: "title", rowHeader: true, cell: row => placeName(row.branch_scope) },
              {
                id: "state",
                header: t("attendance.col.state"),
                card: "status",
                cell: row => <Chip tone={row.closed ? "ok" : "neutral"}>{t(row.closed ? "attendance.close.closed" : "attendance.close.open")}</Chip>,
              },
              {
                id: "issues",
                header: t("attendance.tab.issues"),
                card: "fact",
                cell: row => t(row.closed ? "attendance.close.frozenCount" : "attendance.count", { count: row.open_exceptions }),
              },
              {
                id: "leave",
                header: t("attendance.close.pendingLeave"),
                card: "fact",
                cell: row => t(row.closed ? "attendance.close.frozenCount" : "attendance.count", { count: row.pending_leave }),
              },
              {
                id: "closedAt",
                header: t("attendance.close.closedAt"),
                card: "fact",
                cell: row => (row.close ? <time dateTime={row.close.closed_at}>{fmtDateTime(row.close.closed_at)}</time> : "—"),
              },
              ...(hasLocks
                ? [
                    {
                      id: "lock",
                      header: t("attendance.close.periodLock"),
                      card: "action",
                      cell: row =>
                        row.close?.period_lock_id ? (
                          <Link to="/people/period-locks" search={{ unlock: row.close.period_lock_id }}>
                            {t("attendanceRecords.month.requestUnlock")}
                          </Link>
                        ) : null,
                    } satisfies LongColumn<AttendanceMonthCloseItem>,
                  ]
                : []),
            ]}
          />
        </div>
      }
      onSelect={id => {
        setDismissedAuto(false);
        setSelectedScope(id);
      }}
      record={
        selectedRow
          ? {
              id: selectedRow.branch_scope,
              label: t("attendance.close.pane.title"),
              title: t("attendance.close.pane.title"),
              onClose: () => {
                setSelectedScope(undefined);
                setDismissedAuto(true);
              },
              children: (
                <div className={s.paneBody}>
                  <RecordIdentityBar
                    name={placeName(selectedRow.branch_scope)}
                    badges={<Chip tone={selectedRow.closed ? "ok" : "neutral"}>{t(selectedRow.closed ? "attendance.close.closed" : "attendance.close.open")}</Chip>}
                  />
                  <RecordPaneSection title={t("attendance.close.pane.title")}>
                    <KeyValue
                      density="dense"
                      label={t("attendance.close.pane.title")}
                      items={[
                        {
                          key: "issues",
                          label: t("attendance.tab.issues"),
                          value: t(selectedRow.closed ? "attendance.close.frozenCount" : "attendance.count", { count: selectedRow.open_exceptions }),
                        },
                        {
                          key: "leave",
                          label: t("attendance.close.pendingLeave"),
                          value: t(selectedRow.closed ? "attendance.close.frozenCount" : "attendance.count", { count: selectedRow.pending_leave }),
                        },
                        ...(selectedRow.close
                          ? [
                              { key: "attested", label: t("attendance.close.pane.attestedAt"), value: fmtDateTime(selectedRow.close.attested_at) },
                              { key: "closedAt", label: t("attendance.close.closedAt"), value: fmtDateTime(selectedRow.close.closed_at) },
                            ]
                          : []),
                        // A workplace's own close has no lock of its own; another may cover the month, and only the server can tell.
                        ...(selectedRow.close && !selectedRow.close.period_lock_id
                          ? [{
                              key: "lock",
                              label: t("attendance.close.periodLock"),
                              value: <PeriodLocks>{selectedRow.no_period_lock && <>{t("attendanceRecords.month.closedNoLock", { month: monthText(month) })} </>}</PeriodLocks>,
                            }]
                          : []),
                      ]}
                    />
                  </RecordPaneSection>
                  {selectedRow.close && selectedRow.close.checks.length > 0 ? (
                    <RecordPaneSection title={t("attendance.close.pane.checks")}>
                      <KeyValue
                        density="dense"
                        label={t("attendance.close.pane.checks")}
                        items={selectedRow.close.checks.map((c, i) => {
                          const done = c.ok && c.key !== "undecided";
                          return {
                            key: `${c.key}-${i}`,
                            label: closeCheckLabel(c),
                            value: <Chip tone={done ? "ok" : "warn"}>{t(done ? "enum.checklistState.DONE" : "enum.checklistState.OPEN")}</Chip>,
                          };
                        })}
                      />
                    </RecordPaneSection>
                  ) : null}
                  {selectedRow.close && selectedRow.close.amendments.length > 0 ? (
                    <RecordPaneSection title={t("attendance.close.pane.amendments")}>
                      <KeyValue
                        density="dense"
                        label={t("attendance.close.pane.amendments")}
                        items={selectedRow.close.amendments.map(a => ({
                          key: a.id,
                          label: a.reason,
                          value: <bdi className="num t-xs muted">{fmtDateTime(a.created_at)}</bdi>,
                        }))}
                      />
                    </RecordPaneSection>
                  ) : null}
                  {(selectedRow.branch_scope === "org" || scope.name(selectedRow.branch_scope)) && (!selectedRow.closed || selectedRow.close) && (
                    <CloseActions
                      key={selectedRow.close?.id ?? selectedRow.branch_scope}
                      row={selectedRow}
                      workplace={selectedRow.branch_scope === "org" ? undefined : scope.workplaceId(selectedRow.branch_scope)}
                      month={month}
                      label={placeName(selectedRow.branch_scope)}
                    />
                  )}
                </div>
              ),
            }
          : null
      }
      statusSegments={
        displayItems.length
          ? [
              { id: "closed", content: t("attendance.close.statusRatio", { closed: closedCount, total: displayItems.length }) },
              ...(selectedRow ? [{ id: "selected", tone: "strong" as const, content: placeName(selectedRow.branch_scope) }] : []),
            ]
          : undefined
      }
    />
  );
}

/** The way to the period locks after what is said of them, or only who has it. */
function PeriodLocks({ children }: { children: ReactNode }) {
  const mayLock = useMayLock();
  return mayLock ? <>{children}<Link to="/people/period-locks">{t("attendanceRecords.month.locks")}</Link></> : mayLock === false && t("attendanceClose.askLocks");
}

function CloseActions({ row, workplace, month, label }: { row: AttendanceMonthCloseItem; workplace: string | undefined; month: string; label: string }) {
  const [sheet, setSheet] = useState<"confirm" | null>(null);
  const [preflight, setPreflight] = useState<ClosePreflight | null>(null);
  const check = useCommand({
    run: async (confirm: boolean) => {
      setPreflight(null);
      const result = await preflightClose(month, row.branch_scope);
      if (result.branch_scope !== row.branch_scope || (result.month !== month && result.month !== month + "-01")) {
        throw new Error(t("attendanceRecords.scope.unavailable"));
      }
      return { result, confirm };
    },
    onSuccess: ({ result, confirm }) => {
      setPreflight(result);
      if (confirm && result.can_close) setSheet("confirm");
    },
  });
  return (
    <>
      <CloseConsoleActions
        row={row}
        workplace={workplace}
        activePreflight={preflight}
        preflightError={check.error}
        preflightPending={check.isPending}
        onRunPreflight={() => check.mutate(false)}
        onOpenConfirm={() => check.mutate(true)}
      />
      <Suspense fallback={null}>
        {sheet === "confirm" && preflight?.can_close && !row.closed && (
          <CloseConfirmSheet month={month} branchScope={row.branch_scope} scopeLabel={label} preflight={preflight} onClose={() => setSheet(null)} />
        )}
      </Suspense>
    </>
  );
}

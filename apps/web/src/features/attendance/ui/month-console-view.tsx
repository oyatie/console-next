// SPDX-License-Identifier: LicenseRef-Proprietary
import { useMemo, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { modHint } from "../../../lib/mod-hint";
import { Badge } from "../../../ui/badge/badge";
import { Button } from "../../../ui/button/button";
import { Segmented } from "../../../ui/button/segmented";
import { Chip } from "../../../ui/chip";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { EmptyState } from "../../../ui/empty-state";
import { Kbd } from "../../../ui/kbd/kbd";
import { MonthGridPattern } from "../../../ui/patterns/month-grid";
import type { GridFooterRow } from "../../../ui/person-day-grid/person-day-grid";
import type { SidePaneSpec } from "../../../ui/pane-grid/pane-grid-side";
import type { Range } from "../../../ui/sheet-grid/range";
import { treeQuery, type GridRow } from "../api";
import { hours } from "../domain/day";
import { duration } from "../domain/minutes";
import type { PageState } from "../domain/month-state";
import { refusalText } from "../present";
import { AttendanceTabNav } from "./attendance-head";
import { useAttendancePhaseLine } from "./use-attendance-phase-line";
import { MonthConsoleBottom } from "./month-console-bottom";
import { MonthConsoleSummary } from "./month-console-summary";
import { afterCloseFilter, summarizeDailyFooter, type MonthFilter, type OpenIssueRow, type summarizeMonth } from "../domain/month-console-summary";
import { MonthGridView, type GridAct } from "./month-grid-view";
import { PeriodStepper } from "./period-stepper";
import { ScopePicker, type ScopeSelection } from "./scope-picker";
import type { useDrafts } from "./use-drafts";
import s from "./records.module.css";
import type { ReadState } from "../../../lib/react/query-view";

type Props = {
  grid: ReadState;
  month: string;
  wp?: string;
  entityId?: string;
  empty: boolean;
  rows: readonly GridRow[];
  filteredRows: readonly GridRow[];
  total: number;
  days: readonly string[];
  monthState: PageState;
  filter: MonthFilter;
  onFilter: (f: MonthFilter) => void;
  /** The days an after-close filter asks about, in place of the open exceptions. */
  lateDays?: readonly OpenIssueRow[];
  summary: ReturnType<typeof summarizeMonth>;
  workPatternSummary?: string | null;
  openIssues: readonly OpenIssueRow[];
  draftCount: number;
  refusedDraftCount: number;
  saveWhy: string | null;
  saveOpen: boolean;
  onOpenSave: () => void;
  onGo: (patch: Record<string, unknown>) => void;
  onInspectIssue: (item: OpenIssueRow) => void;
  store: ReturnType<typeof useDrafts>;
  held: boolean;
  range: Range | null;
  onRange: (r: Range) => void;
  act: (a: GridAct) => void;
  notes: ReactNode;
  emptyBlock: ReactNode;
  moreButton: ReactNode;
  selectedDayKey?: string;
  record: SidePaneSpec | null;
  overlays: ReactNode;
};

/** Console `P5` (`MonthGridPattern`) presentation for `/attendance` Month. */
export function MonthConsoleView({
  grid,
  month,
  wp,
  entityId,
  empty,
  rows,
  filteredRows,
  total,
  days,
  monthState,
  filter,
  onFilter,
  lateDays,
  summary,
  workPatternSummary,
  openIssues,
  draftCount,
  refusedDraftCount,
  saveWhy,
  saveOpen,
  onOpenSave,
  onGo,
  onInspectIssue,
  store,
  held,
  range,
  onRange,
  act,
  notes,
  emptyBlock,
  moreButton,
  selectedDayKey,
  record,
  overlays,
}: Props) {
  const closeWhy = summary.blockingCount > 0
    ? t("attendance.monthConsole.closeBlocked.blocking", { count: summary.blockingCount })
    : monthState.state === "CLOSED"
      ? t("attendance.monthConsole.closeBlocked.closed")
      : null;
  const focusedRow = range ? rows.find((r) => r.employee_id === range.focus.row) : undefined;
  const activeRow = focusedRow ?? filteredRows[0] ?? rows[0];
  const dailyFooter = useMemo(() => summarizeDailyFooter(filteredRows, days), [filteredRows, days]);
  const footerRows: readonly GridFooterRow[] = useMemo(() => {
    if (filteredRows.length === 0) return [];
    const hasApprovedOt = dailyFooter.approvedOtMinutes.some((m) => m > 0);
    return [
      {
        key: "worked-headcount",
        label: t("attendance.monthConsole.grid.footer.workedHeadcount"),
        day: (c) => (dailyFooter.workedCount[c] ? dailyFooter.workedCount[c] : null),
        tail: [
          dailyFooter.recognisedMinutes ? duration(dailyFooter.recognisedMinutes) : "–",
          dailyFooter.outsideMinutes ? duration(dailyFooter.outsideMinutes) : "–",
          dailyFooter.unapprovedMinutes ? duration(dailyFooter.unapprovedMinutes) : "–",
          dailyFooter.issueCount > 0 ? t("attendance.count", { count: dailyFooter.issueCount }) : "–",
        ],
      },
      ...(hasApprovedOt
        ? [
            {
              key: "approved-ot",
              label: t("attendance.monthConsole.grid.footer.approvedOvertime"),
              day: (c: number) => (dailyFooter.approvedOtMinutes[c] ? hours(dailyFooter.approvedOtMinutes[c]!) : null),
              tail: [null, null, null, null],
            },
          ]
        : []),
    ];
  }, [filteredRows.length, dailyFooter]);
  const consoleSaveButton = (
    <Button size="sm" variant={saveOpen ? "secondary" : "primary"} className={s.nowrap} disabled={!!saveWhy} onClick={onOpenSave}>
      {t("attendanceRecords.toolbar.save")} <Kbd keys={modHint("S")} />
    </Button>
  );

  const tree = useQuery(treeQuery());
  const treeNodes = Array.isArray(tree.data?.nodes) ? tree.data.nodes : [];
  const entityNodes = treeNodes.filter((n) => n.kind === "LEGAL_ENTITY");
  const workplaceNodes = treeNodes.filter((n) => n.kind === "WORKPLACE");
  const selectedEntity = entityId
    ? entityNodes.find((n) => n.id === entityId)
    : wp
      ? entityNodes.find((n) => n.id === workplaceNodes.find((w) => w.id === wp)?.parent_id)
      : undefined;
  const selectScope = (scope: ScopeSelection) =>
    onGo(
      scope.kind === "LEGAL_ENTITY"
        ? { wp: undefined, kind: "LEGAL_ENTITY", id: scope.id, unit: undefined }
        : scope.kind === "WORKPLACE"
          ? { wp: scope.id, kind: undefined, id: undefined, unit: undefined }
          : { wp: undefined, kind: undefined, id: undefined, unit: undefined },
    );
  const phaseLine = useAttendancePhaseLine();
  const late = afterCloseFilter(filter);
  const lateTitle = late && t(late === "owed" ? "attendanceClose.after.owed" : "attendanceClose.after.scheduled");
  return (
    <MonthGridPattern
      q={grid}
      own={refusalText}
      tabs={<AttendanceTabNav tab="month" />}
      recovery={
        wp || entityId ? (
          <ScopePicker
            includeEntities
            value={wp}
            entityId={entityId}
            onChange={(nextWp) => onGo({ wp: nextWp, kind: undefined, id: undefined, unit: undefined })}
            onSelectScope={selectScope}
          />
        ) : undefined
      }
      head={{
        title: t("attendance.title"),
        titleId: "attendance-month-title",
        meta: phaseLine,
        filters: grid.data && !empty ? (
          <>
            <div className={s.filterPair}>
              <PeriodStepper unit="month" variant="boxed" value={month} onChange={(m) => onGo({ month: m })} />
              <ScopePicker
                compact
                includeEntities
                value={wp}
                entityId={entityId}
                onChange={(nextWp) => onGo({ wp: nextWp, kind: undefined, id: undefined, unit: undefined })}
                onSelectScope={selectScope}
              />
            </div>
            <Segmented
              label={t("attendance.monthConsole.filter.label")}
              size="sm"
              value={filter}
              onChange={onFilter}
              items={[
                { id: "all", label: t("home.inbox.filter.all") },
                { id: "issues", label: t("attendance.monthConsole.filter.issues"), count: summary.issuePeopleCount || undefined, tone: summary.issuePeopleCount > 0 ? "warn" : undefined },
                { id: "overtime", label: t("attendance.monthConsole.filter.overtime"), count: summary.overtimePeopleCount || undefined },
                ...(late ? [{ id: late, label: lateTitle }] : []),
              ]}
            />
          </>
        ) : undefined,
        tools: grid.data && !empty ? (
          <div className={s.headTools}>
            {draftCount > 0 && !grid.error && (
              <>
                <bdi role="status" className={`t-xs muted ${s.nowrap}`}>{t("attendanceRecords.toolbar.unsaved", { count: draftCount, refused: refusedDraftCount })}</bdi>
                {saveWhy ? <DisabledReason layout="disclosure" reason={saveWhy} control={() => consoleSaveButton} /> : consoleSaveButton}
              </>
            )}
            {closeWhy ? (
              <DisabledReason
                layout="disclosure"
                reason={closeWhy}
                control={(dp) => (
                  <Button {...dp} size="sm" variant="secondary" className={[dp.className, s.nowrap].filter(Boolean).join(" ")}>
                    {t("attendance.tab.close")}
                  </Button>
                )}
              />
            ) : (
              <Button size="sm" variant="secondary" className={s.nowrap} onClick={() => onGo({ tab: "close" })}>
                {t("attendance.tab.close")}
              </Button>
            )}
          </div>
        ) : undefined,
        actions: !empty ? (
          <div className={s.headActions}>
            <Chip tone={monthState.state === "CLOSED" ? "info" : monthState.state === "REOPENED" ? "warn" : "neutral"} className={s.nowrap}>
              {monthState.state === "CLOSED"
                ? t("attendance.close.closed")
                : monthState.state === "REOPENED"
                  ? t("attendanceRecords.card.reopenedOpenEnded")
                  : t("attendance.monthConsole.closeStatus.open")}
            </Chip>
            {openIssues.length > 0 && (
              <Button size="sm" variant="primary" className={s.nowrap} onClick={() => onInspectIssue(openIssues[0]!)}>
                {t("attendance.monthConsole.actions.reviewIssues")} <Badge count={openIssues.length} tone="inverse" />
              </Button>
            )}
          </div>
        ) : undefined,
      }}
      summary={
        rows.length > 0 ? (
          <MonthConsoleSummary
            entityNodes={entityNodes}
            entityId={entityId}
            wp={wp}
            selectedEntity={selectedEntity}
            summary={summary}
            workPatternSummary={workPatternSummary}
            openIssues={openIssues}
            onSelectScope={selectScope}
          />
        ) : undefined
      }
      notes={notes}
      grid={
        !rows.length ? emptyBlock : !filteredRows.length ? (
          <EmptyState title={t("attendanceRecords.empty.filteredTitle")} reason={t("attendanceRecords.empty.filteredReason")} actions={<Button onClick={() => onFilter("all")}>{t("attendanceRecords.empty.clear")}</Button>} />
        ) : (
          <>
            <MonthGridView
              rows={filteredRows}
              total={total}
              days={days}
              store={store}
              held={held}
              range={range}
              onRange={onRange}
              act={act}
              consoleOrder
              activeRowId={activeRow?.employee_id}
              tailGroupHeader={t("attendance.monthConsole.grid.tailGroup")}
              footerRows={footerRows}
            />
            {moreButton}
          </>
        )
      }
      bottom={rows.length > 0 ? <MonthConsoleBottom key={filter} title={lateTitle} issues={lateDays ?? openIssues} selectedKey={selectedDayKey} onInspect={onInspectIssue} /> : undefined}
      record={record}
      overlays={overlays}
      statusSegments={rows.length > 0 ? [
        { id: "scope", content: t("attendance.monthConsole.status.scopeSummary", { people: summary.total, days: days.length }) },
        ...(activeRow ? [{ id: "selected", tone: "strong" as const, content: t("attendance.monthConsole.status.selected", { name: activeRow.name, code: activeRow.employee_number ?? "", recognised: activeRow.totals.recognised ? duration(activeRow.totals.recognised) : "–" }) }] : []),
        ...(openIssues.length > 0 ? [{ id: "issues", tone: "attention" as const, content: t("attendance.monthConsole.status.issues", { count: openIssues.length }) }] : []),
      ] : undefined}
    />
  );
}

// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { Band } from "../../../ui/band/band";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { EmptyState } from "../../../ui/empty-state";
import { PaneGrid } from "../../../ui/pane-grid/pane-grid";
import { RecordBannerBand } from "../../../ui/patterns/record-banner-band";
import type { BoardRow, DayBoard, ScheduleTree } from "../api";
import type { ATTENDANCE_MARK } from "../../../lib/labels";
import { baseOf, ledgerParts } from "../domain/grid";
import { closed, pageState } from "../domain/month-state";
import { adjustedText, dayPaneHead, monthText, onLeaveNote, useDeclaredHours, type DayDockMode } from "../present";
import type { AssignTarget } from "./assign-sheet";
import { DayBars } from "./day-bar";
import { DayConsoleRail, DayGroupSections, DayLedgerStats, DayOpenPaneBody, DaySavePaneBody } from "./day-console-rail";
import { DayDetail } from "./day-detail";
import { EntitySummaryStrip } from "./entity-summary-strip";
import { IssueGroups } from "./issue-groups";
import { MonthStateBanner } from "./month-state-banner";
import { OvertimeTold } from "./overtime-press";
import type { ScopeSelection } from "./scope-picker";
import type { DayPart } from "./use-day-parts";
import type { useDrafts } from "./use-drafts";
import { useOvertimePress } from "./use-overtime-press";
import s from "./attendance-console.module.css";

type TreeNode = ScheduleTree["nodes"][number];
type AttendanceMark = (typeof ATTENDANCE_MARK.values)[number];

type Props = {
  board: DayBoard;
  date: string;
  entityId?: string;
  wp?: string;
  issues?: boolean;
  unscheduled?: boolean;
  detail?: boolean;
  mark?: AttendanceMark;
  entityNodes: readonly TreeNode[];
  selectedEntity?: TreeNode;
  parts: readonly DayPart[];
  onTogglePart: (key: string) => void;
  /** Everybody the page lists, and with them the people of days typed elsewhere. */
  rows: readonly BoardRow[];
  people: readonly BoardRow[];
  store: ReturnType<typeof useDrafts>;
  kindOf: (key: string) => string | undefined;
  /** Whether the reader may type hours. */
  writes: boolean;
  drafts: number;
  feedback: string;
  grammarHintId: string;
  save: boolean;
  open: { id: string; own: boolean; mode: DayDockMode } | null;
  onSelectScope: (scope: ScopeSelection) => void;
  onGo: (patch: Record<string, unknown>) => void;
  onSetNote: (note: string) => void;
  /** Absent for a reader who may not give a schedule. */
  onSetAssign?: (target: AssignTarget) => void;
  onSetSave: (save: boolean) => void;
  onSetOpen: (updater: { id: string; own: boolean; mode: DayDockMode } | null | ((prev: { id: string; own: boolean; mode: DayDockMode } | null) => { id: string; own: boolean; mode: DayDockMode } | null)) => void;
};

/** Main workspace body for `/attendance` Day console view. */
export function DayConsoleBody({
  board: b,
  date,
  entityId,
  wp,
  issues,
  unscheduled,
  detail,
  mark,
  entityNodes,
  selectedEntity,
  parts,
  onTogglePart,
  rows,
  people,
  store,
  kindOf,
  writes,
  drafts,
  feedback,
  grammarHintId,
  save,
  open,
  onSelectScope,
  onGo,
  onSetNote,
  onSetAssign,
  onSetSave,
  onSetOpen,
}: Props) {
  const openRow = rows.find(r => r.employee_id === open?.id);
  // A link asks to record a day: one that has its record, or that this reader may not enter, is read.
  const recorded = openRow?.day.entry && openRow.day.entry.kind !== "VOID";
  const mode = open?.mode === "record" && (recorded || !writes || openRow?.own || closed(openRow?.month_state)) ? "view" : open?.mode ?? "view";
  const ledger = ledgerParts(b.ledger);
  // A scope of people all on a leave of absence still lists their groups, but nobody is there to record.
  const nobody = !b.groups.length || b.ledger.people === 0;
  const declaredHours = useDeclaredHours();
  const assign = onSetAssign && ((r: BoardRow) => onSetAssign({ kind: "PERSON", id: r.employee_id, name: r.name }));
  const press = useOvertimePress();
  const openCount = b.marks.blocking + b.marks.decision;
  return (
    <div className={s.dayMain} data-day-board="">
      <div className={s.entitySummaryStack}>
        <EntitySummaryStrip
          entities={entityNodes}
          activeEntityId={entityId}
          hasWorkplaceFilter={Boolean(wp)}
          onSelect={onSelectScope}
        />
        <DayLedgerStats
          ledger={b.ledger}
          date={date}
          scopeLabel={selectedEntity?.name}
          scopeMeta={
            entityNodes.length > 1 && !selectedEntity
              ? t("attendance.scope.entityCount", { count: entityNodes.length })
              : undefined
          }
        />
      </div>

      <PaneGrid
        main={
          <Band as="section" edge="none" inset className={s.dayGroups} aria-label={t("attendance.tab.day")}>
            {feedback ? <div role="status" aria-live="polite" className="muted t-sm">{feedback}</div> : null}
            <OvertimeTold press={press} />
            <MonthStateBanner state={pageState(b.groups.flatMap(g => g.rows.map(r => r.month_state)))} month={date.slice(0, 7)} />
            {!ledger.adds && <RecordBannerBand tone="warn">{t("attendanceRecords.board.ledgerGap")}</RecordBannerBand>}
            {b.issue_groups && b.issue_groups.some(g => g.count > 0) ? (
              <IssueGroups
                groups={b.issue_groups}
                selected={mark}
                onSelect={selectedMark => onGo({ mark: selectedMark, issues: true, unscheduled: undefined })}
              />
            ) : null}
            {writes && !nobody ? (
              <div className="muted t-xs">
                <strong>{t("attendanceRecords.grammar.label")}</strong> · <bdi id={grammarHintId}>{t("attendanceRecords.grammar.hint")}{declaredHours && <> · {t("attendanceRecords.grammar.hoursHint")}</>}</bdi>
              </div>
            ) : null}
            {nobody ? (
              issues || unscheduled || Boolean(entityId) || Boolean(wp) ? (
                <EmptyState
                  title={t("attendanceRecords.empty.filteredTitle")}
                  reason={t("attendanceRecords.board.noIssues")}
                  meta={onLeaveNote(b.ledger.on_leave)}
                  actions={
                    <Button
                      onClick={() =>
                        onGo({
                          issues: undefined,
                          mark: undefined,
                          unscheduled: undefined,
                          wp: undefined,
                          unit: undefined,
                          ...(entityId ? { kind: undefined, id: undefined } : {}),
                        })
                      }
                    >
                      {t("attendanceRecords.empty.clear")}
                    </Button>
                  }
                />
              ) : (
                <EmptyState
                  title={t("attendanceRecords.empty.title")}
                  reason={t("attendanceRecords.empty.reason")}
                  meta={onLeaveNote(b.ledger.on_leave)}
                  actions={onSetAssign && (
                    <Link to="/attendance" search={{ tab: "schedule" }} className={buttonClass("primary")}>
                      {t("attendanceRecords.empty.toSchedule")}
                    </Link>
                  )}
                />
              )
            ) : detail ? (
              <DayDetail
                board={b}
                store={store}
                grammarHintId={grammarHintId}
                onNote={onSetNote}
                writes={writes}
                onAssign={assign}
              />
            ) : (
              <DayBars days={rows.map(r => r.day)} labels={rows.map(r => `${r.name} ${r.employee_number ?? ""}`)} scaled>
                <DayGroupSections
                  groups={b.groups}
                  date={date}
                  grammarHintId={grammarHintId}
                  press={press}
                  drafts={store.drafts}
                  onPutDraft={writes ? (key, value, entryId) =>
                    store.put(key, value ? { value, base: baseOf(store.drafts, key, entryId) } : null)
                  : undefined}
                  parts={parts}
                  onTogglePart={onTogglePart}
                  onOpenRow={r => onSetOpen({ id: r.employee_id, own: r.own, mode: "view" })}
                  onAssignRow={assign}
                />
              </DayBars>
            )}
            <DayConsoleRail
              peopleCount={b.ledger.people}
              openCount={openCount}
              groups={b.groups.map(g => ({ ...g, rows: [...g.rows, ...parts.flatMap(p => p.group === g && p.open ? p.rows : [])] }))}
              date={date}
              drafts={store.drafts}
              onSetDrafts={writes ? store.set : undefined}
              onSetNote={onSetNote}
              onGoIssues={() => onGo({ issues: true, detail: undefined })}
            />
          </Band>
        }
        record={
          save
            ? {
                id: "day-save",
                label: t("attendanceRecords.save.title", { count: drafts }),
                title: t("attendanceRecords.save.title", { count: drafts }),
                meta: monthText(date.slice(0, 7)),
                onClose: () => onSetSave(false),
                children: (
                  <DaySavePaneBody
                    key={store.scope}
                    drafts={store.drafts}
                    rows={people}
                    kindOf={kindOf}
                    month={date.slice(0, 7)}
                    onClose={() => onSetSave(false)}
                    onSaved={(r, settled) => {
                      store.saved(settled);
                      onSetSave(false);
                      onSetNote([t("attendanceRecords.receipt.saved", { saved: r.saved, opens: r.opens.blocking + r.opens.decision }), ...adjustedText(r.adjusted, (id) => people.find((row) => row.employee_id === id)?.name)].join(" · "));
                    }}
                  />
                ),
              }
            : open
              ? {
                  id: open.id,
                  ...dayPaneHead(mode, date, openRow),
                  onClose: () => onSetOpen(null),
                  children: (
                    <DayOpenPaneBody
                      employeeId={open.id}
                      date={date}
                      own={open.own || !!openRow?.own}
                      alone={openRow?.own_alone}
                      mode={mode}
                      onModeChange={mode => onSetOpen(o => o && { ...o, mode })}
                      onClose={() => onSetOpen(null)}
                      onSetNote={onSetNote}
                    />
                  ),
                }
              : null
        }
      />
    </div>
  );
}

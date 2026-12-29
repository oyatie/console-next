// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ComponentProps } from "react";
import { Link } from "@tanstack/react-router";
import { ChevronDown, ChevronRight } from "lucide-react";
import { t } from "@console/i18n";
import { todayKst } from "../../../lib/pure/today";
import { QueryState } from "../../../lib/react/query-state";
import { Band } from "../../../ui/band/band";
import { Button } from "../../../ui/button/button";
import { ItemList } from "../../../ui/item-list/item-list";
import { StatRow } from "../../../ui/key-value/key-value";
import { RecordPaneSection } from "../../../ui/patterns/list-record-parts";
import { type DayBoard } from "../api";
import { boardCell, cellKey, fillable, fillSchedule } from "../domain/grid";
import { boardGroupMeta, fillText, refusalText, subjectsLabel, type DayDockMode } from "../present";
import { ShiftScale } from "../../../ui/shift-bar/shift-bar";
import { DayDock, SaveDock } from "./attendance-parts";
import { DayRow } from "./day-row";
import type { useOvertimePress } from "./use-overtime-press";
import type { DayPart } from "./use-day-parts";
import r from "./records.module.css";
import s from "./attendance-console.module.css";

type DayGroup = DayBoard["groups"][number];
type Row = DayGroup["rows"][number];
type DraftMap = ComponentProps<typeof SaveDock>["drafts"];
type KindFn = ComponentProps<typeof SaveDock>["kindOf"];

export function DayLedgerStats({
  ledger,
  date,
  scopeLabel,
  scopeMeta,
}: {
  ledger: DayBoard["ledger"];
  date: string;
  scopeLabel?: string;
  scopeMeta?: string;
}) {
  if (ledger.people <= 0) return null;
  // A record can only still be waited for today: a past day that owes none lies before the company started.
  const clockedIn = ledger.clocked_in ?? 0, waiting = date === todayKst() ? ledger.pending - clockedIn : 0;
  return (
    <StatRow
      label={t("attendanceRecords.toolbar.label")}
      items={[
        {
          key: "people",
          label: subjectsLabel(scopeLabel ?? t("attendance.monthConsole.summary.scope"), ledger.on_leave),
          value: t("attendance.people", { count: ledger.people }),
          meta: scopeMeta,
        },
        ...(clockedIn > 0 ? [{ key: "clockedIn", label: t("attendanceOverview.day.part.clocked_in"), value: clockedIn }] : []),
        ...(waiting > 0 ? [{ key: "waiting", label: t("attendanceOverview.day.part.waiting"), value: waiting }] : []),
        ...(ledger.normal > 0 ? [{ key: "normal", label: t("attendanceRecords.ledger.normal", { count: ledger.normal }), value: ledger.normal, tone: "ok" as const }] : []),
        ...(ledger.no_record > 0 ? [{ key: "noRecord", label: t("attendanceRecords.mark.NO_RECORD"), value: ledger.no_record, tone: "danger" as const }] : []),
        ...(ledger.missing_out > 0 ? [{ key: "missingOut", label: t("attendanceRecords.mark.MISSING_OUT"), value: ledger.missing_out, tone: "danger" as const }] : []),
        ...(ledger.late_or_early > 0 ? [{ key: "lateEarly", label: t("attendanceRecords.ledger.late_or_early", { count: ledger.late_or_early }), value: ledger.late_or_early, tone: "warn" as const }] : []),
        ...(ledger.no_schedule > 0 ? [{ key: "unscheduled", label: t("attendanceRecords.mark.NO_SCHEDULE"), value: ledger.no_schedule, tone: "warn" as const }] : []),
      ]}
    />
  );
}

export function DayGroupSections({
  groups,
  date,
  grammarHintId,
  press,
  drafts,
  onPutDraft,
  parts,
  onTogglePart,
  onOpenRow,
  onAssignRow,
}: {
  groups: readonly DayGroup[];
  date: string;
  grammarHintId: string;
  press: ReturnType<typeof useOvertimePress>;
  drafts: DraftMap;
  onPutDraft?: (key: string, value: string | null, entryId: string | null) => void;
  parts: readonly DayPart[];
  onTogglePart: (key: string) => void;
  onOpenRow: (row: Row) => void;
  onAssignRow?: (row: Row) => void;
}) {
  const list = (rows: readonly Row[]) => (
    <div className={s.groupRows}>
      {rows.map(r => (
        <div key={r.employee_id} className={s.groupRowWrap}>
          <DayRow
            row={r}
            press={press}
            grammarHintId={grammarHintId}
            draft={drafts[cellKey(r.employee_id, date)]}
            onDraft={onPutDraft && (v => onPutDraft(cellKey(r.employee_id, date), v, r.day.entry?.id ?? null))}
            onOpen={() => onOpenRow(r)}
            onAssign={onAssignRow && (() => onAssignRow(r))}
          />
        </div>
      ))}
    </div>
  );
  return (
    <>
      <Band edge="bottom" className={r.boardHeadDock} data-board-head="">
        <div className={r.boardHead}>
          <div>{t("attendanceRecords.board.status")}</div>
          <div>{t("attendanceRecords.board.person")}</div>
          <div className={r.hours}><ShiftScale /><div>{t("attendanceRecords.board.time")}</div></div>
          <div>{t("attendanceRecords.board.result")}</div>
          <div>{t("attendanceRecords.board.nextAction")}</div>
        </div>
      </Band>
      {groups.map(g => (
        <section key={`${g.workplace_id}-${g.unit_id}`} className={s.groupSection}>
          <div className={s.scheduleHeader}>
            <div>
              <h3 className="t-label">{g.name}</h3>
              <bdi className="muted t-xs">
                {boardGroupMeta(g)}
              </bdi>
            </div>
          </div>
          {g.rows.length > 0 && list(g.rows)}
          {parts.filter(p => p.group === g).map(p => (
            <div key={p.key}>
              <Button size="sm" variant="ghost" aria-expanded={p.open} onClick={() => onTogglePart(p.key)}>
                {p.open ? <ChevronDown size={14} aria-hidden /> : <ChevronRight size={14} aria-hidden />}
                {t(`attendanceOverview.day.part.${p.part}`)} {t("attendance.people", { count: p.count })}
              </Button>
              {p.open && p.read && <QueryState q={p.read} own={refusalText} inline>{() => list(p.rows)}</QueryState>}
            </div>
          ))}
        </section>
      ))}
    </>
  );
}

export function DayConsoleRail({
  peopleCount,
  openCount,
  groups,
  date,
  drafts,
  onSetDrafts,
  onSetNote,
  onGoIssues,
}: {
  peopleCount: number;
  openCount: number;
  groups: readonly DayGroup[];
  date: string;
  drafts: DraftMap;
  onSetDrafts?: (next: DraftMap) => void;
  onSetNote: (msg: string) => void;
  onGoIssues: () => void;
}) {
  // A group is listed for what holds the month, and for what can be entered here though nothing holds yet: a schedule
  // before the first one, a record of a day before the company started.
  const empty = groups.map(g => ({ g, cells: g.rows.map(boardCell) })).filter(({ g, cells }) => g.marks.blocking > 0 || (onSetDrafts && cells.some(c => fillable(c) || (c.unscheduled && !c.entryId))));
  if (peopleCount <= 0 || (openCount === 0 && empty.length === 0)) return undefined;
  return (
    <RecordPaneSection
      title={t("attendanceRecords.rail.title")}
      trailing={
        openCount > 0 ? (
          <Button size="sm" variant="secondary" onClick={onGoIssues}>
            {t("attendanceRecords.rail.process", { count: openCount })}
          </Button>
        ) : undefined
      }
    >
      {empty.length > 0 ? (
        <ItemList
          label={t("attendanceRecords.rail.groups")}
          items={empty.map(({ g, cells }) => ({
            key: `${g.workplace_id}-${g.unit_id}`,
            text: g.marks.blocking > 0 ? t("attendanceRecords.rail.groupLine", { name: g.name, blocking: g.marks.blocking }) : g.name,
            end: onSetDrafts && cells.some(fillable) ? (
              <Button
                size="sm"
                onClick={() => {
                  const result = fillSchedule(cells, drafts);
                  onSetDrafts(result.drafts);
                  onSetNote(fillText(result));
                }}
              >
                {t("attendanceRecords.rail.asScheduled")}
              </Button>
            ) : g.no_schedule > 0 ? (
              <Link
                to="/attendance"
                search={{ tab: "day", date, wp: g.workplace_id ?? undefined, unit: g.unit_id ?? undefined, unscheduled: true }}
              >
                {t("attendanceRecords.unscheduled.view", { count: g.no_schedule })}
              </Link>
            ) : undefined,
          }))}
        />
      ) : null}
    </RecordPaneSection>
  );
}

export function DaySavePaneBody({
  drafts,
  rows,
  kindOf,
  month,
  onClose,
  onSaved,
}: {
  drafts: DraftMap;
  rows: readonly Row[];
  kindOf: KindFn;
  month: string;
  onClose: () => void;
  onSaved: (r: { saved: number; opens: { blocking: number; decision: number }; adjusted?: { employee_id: string; work_date: string; kind: string; minutes: number }[] }, settled: DraftMap) => void;
}) {
  return (
    <SaveDock
      variant="pane"
      drafts={drafts}
      rows={rows}
      kindOf={kindOf}
      month={month}
      onClose={onClose}
      onFocusCell={onClose}
      onSaved={onSaved}
    />
  );
}

export function DayOpenPaneBody({
  employeeId,
  date,
  own,
  alone,
  mode,
  onModeChange,
  onClose,
  onSetNote,
}: {
  employeeId: string;
  date: string;
  own: boolean;
  alone?: boolean;
  mode: DayDockMode;
  onModeChange: (mode: DayDockMode) => void;
  onClose: () => void;
  onSetNote: (msg: string) => void;
}) {
  return (
    <DayDock
      variant="pane"
      employeeId={employeeId}
      date={date}
      own={own}
      alone={alone}
      mode={mode}
      onModeChange={onModeChange}
      onClose={onClose}
      onRewrite={() => onModeChange("record")}
      onDone={m => {
        onClose();
        onSetNote(m);
      }}
    />
  );
}

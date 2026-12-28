// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ComponentProps } from "react";
import { Link } from "@tanstack/react-router";
import { ChevronDown, ChevronRight } from "lucide-react";
import { t } from "@console/i18n";
import { QueryState } from "../../../lib/react/query-state";
import { Band } from "../../../ui/band/band";
import { Button } from "../../../ui/button/button";
import { ItemList } from "../../../ui/item-list/item-list";
import { StatRow } from "../../../ui/key-value/key-value";
import { RecordPaneSection } from "../../../ui/patterns/list-record-parts";
import { type DayBoard } from "../api";
import { cellKey, dayFacts, fillSchedule } from "../domain/grid";
import { closed } from "../domain/month-state";
import { boardGroupMeta, fillText, refusalText, subjectsLabel, type DayDockMode } from "../present";
import { DayDock } from "./day-dock";
import { DayRow } from "./day-row";
import { SaveDock } from "./save-dock";
import type { DayPart } from "./use-day-parts";
import r from "./records.module.css";
import s from "./attendance-console.module.css";

type DayGroup = DayBoard["groups"][number];
type Row = DayGroup["rows"][number];
type DraftMap = ComponentProps<typeof SaveDock>["drafts"];
type KindFn = ComponentProps<typeof SaveDock>["kindOf"];

export function DayLedgerStats({
  ledger,
  scopeLabel,
  scopeMeta,
}: {
  ledger: DayBoard["ledger"];
  scopeLabel?: string;
  scopeMeta?: string;
}) {
  if (ledger.people <= 0) return null;
  const clockedIn = ledger.clocked_in ?? 0, waiting = ledger.pending - clockedIn;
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
  drafts: DraftMap;
  onPutDraft: (key: string, value: string | null, entryId: string | null) => void;
  parts: readonly DayPart[];
  onTogglePart: (key: string) => void;
  onOpenRow: (row: Row) => void;
  onAssignRow: (row: Row) => void;
}) {
  const list = (rows: readonly Row[]) => (
    <div className={s.groupRows}>
      {rows.map(r => (
        <div key={r.employee_id} className={s.groupRowWrap}>
          <DayRow
            row={r}
            grammarHintId={grammarHintId}
            draft={drafts[cellKey(r.employee_id, date)]}
            onDraft={v => onPutDraft(cellKey(r.employee_id, date), v, r.day.entry?.id ?? null)}
            onOpen={() => onOpenRow(r)}
            onAssign={() => onAssignRow(r)}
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
          <div>{t("attendanceRecords.board.time")}</div>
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
  blockingGroups,
  date,
  drafts,
  onSetDrafts,
  onSetNote,
  onGoIssues,
}: {
  peopleCount: number;
  openCount: number;
  blockingGroups: readonly DayGroup[];
  date: string;
  drafts: DraftMap;
  onSetDrafts: (next: DraftMap) => void;
  onSetNote: (msg: string) => void;
  onGoIssues: () => void;
}) {
  if (peopleCount <= 0 || (openCount === 0 && blockingGroups.length === 0)) return undefined;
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
      {blockingGroups.length > 0 ? (
        <ItemList
          label={t("attendanceRecords.rail.groups")}
          items={blockingGroups.map(g => ({
            key: `${g.workplace_id}-${g.unit_id}`,
            text: t("attendanceRecords.rail.groupLine", { name: g.name, blocking: g.marks.blocking }),
            end: g.rows.some(r => r.day.marks.includes("NO_RECORD")) ? (
              <Button
                size="sm"
                onClick={() => {
                  const result = fillSchedule(
                    g.rows.map(r => ({
                      key: cellKey(r.employee_id, date),
                      planKind: r.day.plan.kind,
                      entryId: r.day.entry?.id ?? null,
                      own: r.own,
                      closed: closed(r.month_state),
                      ...dayFacts(date, r.day),
                    })),
                    drafts,
                  );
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
  onSaved: (r: { saved: number; opens: { blocking: number; decision: number }; adjusted?: { employee_id: string; work_date: string; kind: string; minutes: number }[] }, keys: string[]) => void;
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
  mode,
  onModeChange,
  onClose,
  onSetNote,
}: {
  employeeId: string;
  date: string;
  own: boolean;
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

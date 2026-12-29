// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { ATTENDANCE_EVIDENCE, label } from "../../../lib/labels";
import { useLiveHold } from "../../../lib/live/hold";
import { QueryState } from "../../../lib/react/query-state";
import { Button } from "../../../ui/button/button";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { DockSheet } from "../../../ui/dock-sheet/dock-sheet";
import { ItemList } from "../../../ui/item-list/item-list";
import { Chip } from "../../../ui/chip";
import { Table } from "../../../ui/table";
import { KeyValue } from "../../../ui/key-value/key-value";
import { MonthGridPaneBody } from "../../../ui/patterns/month-grid-parts";
import { Tabs } from "../../../ui/tabs/tabs";
import { personMonthQuery, type Day, type DayWithPlannedVsActual, type Entry } from "../api";
import { duration } from "../domain/minutes";
import { undecided } from "../domain/grid";
import { toKeep } from "../domain/month-console-summary";
import { closed } from "../domain/month-state";
import { bucketsText, clockedText, clockText, closedText, dateText, entryText, leftOutText, outsideText, plannedVsActualSummaryText, refusalText, shiftText, shortText, useDeclaredHours, type DayDockMode } from "../present";
import { DayBar, DayBars } from "./day-bar";
import { EntryForm } from "./entry-form";
import { HoursForm } from "./hours-form";
import { KeepRecords } from "./keep-records";
import { MarkChip } from "./mark-chip";
import { OvertimePress, OvertimeTold } from "./overtime-press";
import { useAttendanceRights } from "./use-attendance-rights";
import { useOvertimePress } from "./use-overtime-press";
import s from "./records.module.css";

/**
 * One person-day (A3 day sheet), docked beside the grid: day (plan, record, recognition and what it means), source (the
 * entries behind it and where each came from), and history (every change, voids struck through).
 * Its verbs: record of an empty day, correction (a new value with a reason), void (back to empty, kept as history),
 * record again after a void (type in the grid again), and, while hours entry is released, the day's hours as work lines.
 * The own row and a closed month are read-only; a reader who may not write hours has no verbs.
 */
export function DayDock({ employeeId, date, own, alone = false, variant = "dock", mode: controlledMode, onModeChange, onClose, onRewrite, onDone }: {
  employeeId: string;
  date: string;
  own: boolean;
  /** The reader's own day, which nobody else may record: its overtime still waits for somebody else. */
  alone?: boolean;
  variant?: "dock" | "pane";
  mode?: DayDockMode;
  onModeChange?: (mode: DayDockMode) => void;
  onClose: () => void;
  onRewrite: () => void;
  onDone: (message: string) => void;
}) {
  useLiveHold(variant === "pane");
  const month = useQuery(personMonthQuery(employeeId, date.slice(0, 7)));
  const declaredHours = useDeclaredHours();
  const press = useOvertimePress();
  const { writes } = useAttendanceRights();
  const [tab, setTab] = useState("day");
  const [uncontrolledMode, setUncontrolledMode] = useState<DayDockMode>("view");
  const mode = controlledMode ?? uncontrolledMode;
  const setMode = (next: DayDockMode) => {
    if (onModeChange) onModeChange(next);
    else setUncontrolledMode(next);
  };
  const day = month.data?.days.find((d) => d.date === date);
  const history = (month.data?.history ?? []).filter((h) => h.date === date);
  const entry = day?.entry ?? null;
  const sources = entry && !entry.undone && entry.kind !== "VOID" ? [entry] : [];
  // The clock times on screen: a form's save decides about these, never about later ones.
  const seen = { clock: day?.clock, clockedAt: (day?.clock_difference ?? day?.kept)?.clocked_at };
  const state = day?.month_state ?? month.data?.month_state;
  const locked = own ? t("attendanceRecords.grid.ownRow") : closed(state) ? closedText(date) : null;
  if (mode === "hours" && declaredHours && month.data && !locked) {
    // Keyed per person-day: a draft never carries over to another day.
    return <HoursForm key={`${employeeId}:${date}`} entry={entry} {...seen} employeeId={employeeId} name={month.data.name} date={date} variant={variant} onClose={() => setMode("view")} onDone={(m) => (setMode("view"), onDone(m))} />;
  }
  const empty = !entry || entry.kind === "VOID";
  if (mode !== "view" && mode !== "hours" && (mode === "record" ? empty && month.data && !locked : entry)) {
    return <EntryForm employeeId={employeeId} mode={mode} entry={entry} {...seen} name={month.data?.name ?? ""} date={date} planKind={day?.plan.kind} variant={variant} onClose={() => setMode("view")} onDone={(m) => (setMode("view"), onDone(m))} />;
  }
  const verb = (label: string, go: () => void) =>
    writes && (locked ? <DisabledReason reason={locked} control={(p) => <Button {...p}>{label}</Button>} /> : <Button onClick={go}>{label}</Button>);
  const actions = (
    <div className={s.dayActions}>
      <Button onClick={onClose}>{t("attendance.close")}</Button>
      <div className="row">
        {entry && entry.kind !== "VOID" && verb(t("attendanceRecords.day.correct"), () => setMode("correct"))}
        {entry && entry.kind !== "VOID" && verb(t("attendanceRecords.day.void"), () => setMode("void"))}
        {month.data && empty && verb(t("attendanceRecords.day.rewrite"), onRewrite)}
        {month.data && declaredHours && verb(t("attendance.hours.open"), () => setMode("hours"))}
        {/* A closed month still takes this: it says who read the clock times and changes no hours. */}
        {writes && !own && <KeepRecords days={toKeep(day?.clock_difference)} />}
        {writes && !own && entry && day?.kept && <KeepRecords undo days={[{ entry_id: entry.id, clocked_at: day.kept.clocked_at }]} />}
        <OvertimePress press={press} days={undecided(employeeId, date, entry?.id, day?.recognition.excess_open, locked !== null || alone)} />
        <OvertimePress press={press} days={undecided(employeeId, date, entry?.id, day?.recognition.post_approved, locked !== null || alone)} undo />
      </div>
    </div>
  );
  const body = (
    // The person's month is the whole pane, so its refusal says who can grant and offers the request, as a page does;
    // the screen beside a pane stays open, so the pane's refusal names the item, not the screen.
    <>
    <OvertimeTold press={press} undo={false} />
    <QueryState q={month} own={refusalText} deniedTitle={variant === "pane" ? t("common.denied.panel") : undefined}>
      {() => (
        <Tabs
          label={t("attendanceRecords.day.tabs")}
          selected={tab}
          onSelect={setTab}
          items={(["day", "source", "history"] as const).map((id) => ({ id, label: t(`attendanceRecords.day.tab.${id}`) }))}
        >
          {(id) => (id === "day" && day ? <DayPanel day={day} /> : id === "source" || id === "history" ? <History rows={id === "source" ? sources : history.map((h) => h.entry)} /> : null)}
        </Tabs>
      )}
    </QueryState>
    </>
  );
  if (variant === "pane") {
    return (
      <MonthGridPaneBody
        footer={
          <>
            <div className="t-xs muted">{t("attendanceRecords.recognition.basis")}</div>
            {actions}
          </>
        }
      >
        {body}
      </MonthGridPaneBody>
    );
  }
  return (
    <DockSheet
      open
      kicker={month.data ? `${month.data.name} ${month.data.employee_number ?? ""}` : t("common.loading")}
      title={t("attendanceRecords.day.title", { date: dateText(date) })}
      onClose={onClose}
      consequence={t("attendanceRecords.recognition.basis")}
      actions={actions}
    >
      {body}
    </DockSheet>
  );
}

/** Whether the clocked times wait for a record, or came after the close and need HR or not, and what is in no hours. */
function clockState({ clock_difference: late, kept }: Day) {
  if (!late) return t(kept ? "attendanceClose.after.kind" : "me.attendance.desk.state.UNCOUNTED");
  return [t(late.owed ? "attendanceClose.after.owed" : "attendanceClose.after.scheduled"), shortText(late), outsideText(late)].filter(Boolean).join(" · ");
}

function DayPanel({ day }: { day: Day }) {
  const r = day.recognition;
  const pva = (day as DayWithPlannedVsActual).planned_vs_actual;
  return (
    <>
      <DayBars days={[day]} labels={[dateText(day.date)]}><DayBar day={day} /></DayBars>
      <KeyValue
        items={[
          { key: "plan", label: t("attendanceRecords.day.plan"), value: day.plan.shift ? shiftText(day.plan.shift) : t(`attendance.dayKind.${day.plan.kind}`) },
          { key: "recorded", label: t("attendanceRecords.day.recorded"), value: day.entry ? entryText(day.entry.kind, day.entry.segments, day.entry.declared, day.entry.break_minutes) : t("attendanceRecords.day.none") },
          ...(day.clock ? [{ key: "clock", label: t("me.attendance.records.title"), value: [clockedText(day.clock), clockState(day)].join(" · ") }] : []),
          ...(day.kept ? [{ key: "kept", label: t("attendanceClose.keep.label"), value: [day.kept.by_name, fmtDateTime(day.kept.at), leftOutText([day.kept])].join(" · ") }] : []),
          ...(pva ? [{ key: "pva", label: t("attendance.pva.label"), value: plannedVsActualSummaryText(pva) }] : []),
          ...(pva?.buckets && bucketsText(pva.buckets) ? [{ key: "classified", label: t("attendance.hours.classified"), value: bucketsText(pva.buckets) }] : []),
          { key: "recognised", label: t("attendanceRecords.day.recognised"), value: day.entry ? t("attendanceOverview.day.sourceBasis", { source: t(`attendanceRecords.source.${day.entry.source}`), recognised: duration(r.recognised), regular: duration(r.regular) }) : t("attendanceRecords.day.recognisedValue", { recognised: duration(r.recognised), regular: duration(r.regular) }) },
          { key: "outside", label: t("attendanceRecords.day.outside"), value: t("attendanceRecords.day.outsideValue", { outside: duration(r.outside_scheduled ?? r.approved + r.early_unrecognised + r.late_unrecognised), open: duration(r.excess_open ?? r.early_unrecognised + r.late_unrecognised) }) },
          { key: "notWorked", label: t("attendanceRecords.day.notWorked"), value: t("attendanceRecords.day.notWorkedValue", { late: r.late_in, early: r.early_out, away: r.away }) },
          ...(day.week_elsewhere_minutes ? [{ key: "weekElsewhere", label: t("attendanceRecords.day.weekElsewhere"), value: duration(day.week_elsewhere_minutes) }] : []),
        ]}
      />
      {day.intervals ? <><h3>{t("attendanceOverview.day.minutes")}</h3><Table label={t("attendanceOverview.day.minutes")} rows={day.intervals} rowId={i => `${i.start}-${i.end}-${i.category}`} columns={[
        { header: t("attendanceOverview.day.interval"), card: "title", rowHeader: true, cell: i => t("attendancePatterns.shift.span", { start: clockText(i.start), end: clockText(i.end) }) },
        { header: t("attendanceOverview.day.minuteCount"), card: "fact", cell: i => t("attendanceOverview.day.minuteValue", { count: i.minutes }) },
        { header: t("attendance.col.kind"), card: "fact", cell: i => t(`attendanceOverview.interval.${i.category}`) },
        { header: t("attendanceRecords.day.recognised"), card: "status", cell: i => t(i.recognised ? "attendanceOverview.day.counted" : "attendanceOverview.day.excluded") },
        { header: t("attendanceOverview.day.reason"), card: "fact", cell: i => t(`attendanceOverview.reason.${i.reason_code}`) },
      ]} /></> : null}
      {day.marks.length > 0 && <div className="row">{day.marks.map((m) => <MarkChip key={m} mark={m} declared={day.entry?.kind === "DECLARED"} />)}</div>}
    </>
  );
}

function History({ rows }: { rows: Entry[] }) {
  if (!rows.length) return <p className="muted">{t("attendanceRecords.day.noHistory")}</p>;
  return (
    <ItemList
      label={t("attendanceRecords.day.historyLabel")}
      items={rows.map((e) => ({
        key: e.id,
        text: (
          <>
            {e.kind === "VOID" || e.undone ? <s>{entryText(e.kind, e.segments, e.declared)}</s> : entryText(e.kind, e.segments, e.declared)} · <Chip>{t(`attendanceRecords.source.${e.source}`)}</Chip> · {label(ATTENDANCE_EVIDENCE, e.evidence_kind)}
            {e.reason && <> · {e.reason}</>}
            {e.undone && <> · {t("attendanceRecords.day.undone")}</>}
          </>
        ),
        end: <span className="muted">{e.created_by_name} {fmtDateTime(e.created_at)}</span>,
      }))}
    />
  );
}

// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState, type ReactNode } from "react";
import { t } from "@console/i18n";
import { fmtDateShortWeekday, fmtMinutes, fmtMonth, fmtWeekday } from "@console/i18n/format";
import { addDays, nextMonthFirst } from "../../../ui/date/days";
import { PaneHead } from "../../../ui/pane-grid/pane-grid";
import { RecordDays, RecordMarkKey, RecordNow } from "../../../ui/patterns/record-days-parts";
import { GridCellBadge, PersonDayGrid, type DayColumn } from "../../../ui/person-day-grid/person-day-grid";
import { compactHours, dayState, isRestDay, refusedByDate, type OwnDay, type OwnMonth } from "../domain/own-month";
import { clockedText, entryText, leftOutText, overtimeOf, planText, stateText } from "../present";
import { OvertimeBadge } from "./overtime-badge";

const TITLE = "me-attendance-month";
const DOT = "·", NOW = "○", FIX = "▲", UNCOUNTED = "…";
// The key's sample hours.
const APPROVED = `+${compactHours(120)}`, WAITING = `+${compactHours(90)}`;
const NEEDS_FIXING = new Set(["NO_RECORD", "MISSING_OUT", "NO_SCHEDULE"]);
const SHORT = { LATE: "attendance.monthConsole.grid.badge.late", EARLY_OUT: "attendance.monthConsole.grid.badge.earlyOut", AWAY: "attendance.monthConsole.grid.badge.away" } as const;

const planGlyph = ({ plan, off_work, half_leave }: OwnDay): ReactNode => {
  if (off_work === "ANNUAL_LEAVE") return <GridCellBadge tone="annual">{t("attendanceRecords.cell.ANNUAL_LEAVE")}</GridCellBadge>;
  if (off_work) return stateText(off_work);
  if (half_leave) return <GridCellBadge tone="half">{t("leave.type.halfMark")}</GridCellBadge>;
  if (plan.holiday_work) return t("me.attendance.desk.shift.holiday");
  if (plan.kind !== "WORK" || !plan.shift) return null;
  return t(plan.shift.end > 1440 ? "me.attendance.desk.shift.night" : "me.attendance.desk.shift.day");
};

function recordGlyph(day: OwnDay, refused: number): ReactNode {
  const state = dayState(day);
  if (state === "WORKING") return <RecordNow>{NOW}</RecordNow>;
  if (state === "UNCOUNTED" || state === "AFTER_CLOSE") return UNCOUNTED;
  if (state && NEEDS_FIXING.has(state)) return <GridCellBadge tone="blocking">{FIX}</GridCellBadge>;
  if (state === "ABSENT") return <GridCellBadge tone="absent">{t("attendanceRecords.cell.ABSENT")}</GridCellBadge>;
  const overtime = overtimeOf(day, refused)[0];
  if (overtime) return <OvertimeBadge mark={overtime} />;
  if (state && state in SHORT) return <GridCellBadge tone="late">{t(SHORT[state as keyof typeof SHORT])}</GridCellBadge>;
  if (state === "OUTSIDE_WORK" || state === "BUSINESS_TRIP") return t(`attendanceRecords.cell.${state}`);
  return day.worked_minutes ? <GridCellBadge tone="dot">{DOT}</GridCellBadge> : null;
}

const ROWS = ["plan", "record"] as const;
type Row = (typeof ROWS)[number];

/** My month in two rows, the schedule over the record; choosing a day shows its week below. */
export function MeMonthGrid({ data, today, day: chosen, onDay }: { data: OwnMonth; today: string; day: string; onDay: (date: string) => void }) {
  const first = `${data.month}-01`;
  const byDate = new Map(data.days.map(d => [d.date, d]));
  const refused = refusedByDate(data);
  const dates: string[] = [];
  for (let d = first; d < nextMonthFirst(first); d = addDays(d, 1)) dates.push(d);
  const days = dates.map((date): DayColumn => {
    const day = byDate.get(date);
    return {
      key: date,
      label: fmtWeekday(date),
      sub: date === today ? <RecordNow date>{Number(date.slice(8))}</RecordNow> : <strong>{Number(date.slice(8))}</strong>,
      tone: day && isRestDay(day) ? "rest" : undefined,
    };
  });
  const holidays = dates.flatMap(date => byDate.get(date)?.plan.holiday_name ? [`${fmtDateShortWeekday(date)} ${byDate.get(date)!.plan.holiday_name}`] : []);

  const describe = (row: Row, index: number) => {
    const day = byDate.get(dates[index]!);
    if (!day) return fmtDateShortWeekday(dates[index]);
    const state = dayState(day);
    const parts = row === "plan"
      ? [planText(day)]
      : [
          state && stateText(state),
          leftOutText(day),
          day.entry && entryText(day.entry),
          clockedText(day, "in_minutes"),
          clockedText(day, "out_minutes"),
          day.worked_minutes !== undefined && fmtMinutes(day.worked_minutes),
          ...overtimeOf(day, refused.get(day.date) ?? 0).map(o => `${o.word} ${fmtMinutes(o.minutes)}`),
        ];
    return [fmtDateShortWeekday(day.date), ...parts.filter(Boolean)].join(" · ");
  };
  const [row, setRow] = useState<string>("record");
  const at = { row, col: chosen };

  return (
    <section aria-labelledby={TITLE}>
      <PaneHead titleId={TITLE} title={t("me.attendance.desk.month.title", { month: fmtMonth(data.month, "name") })} meta={holidays.length ? holidays.join(" · ") : undefined} />
      <RecordDays>
        <PersonDayGrid<Row>
          label={t("me.attendance.desk.month.title", { month: fmtMonth(data.month) })}
          total={ROWS.length}
          rows={ROWS}
          rowKey={row => row}
          lead={[{ key: "kind", header: t("me.attendance.desk.month.kind"), width: "code", cell: row => t(`me.attendance.desk.month.${row}`) }]}
          days={days}
          tail={[]}
          cell={(row, index) => {
            const day = byDate.get(dates[index]!);
            return day && (row === "plan" ? planGlyph(day) : recordGlyph(day, refused.get(day.date) ?? 0));
          }}
          look={() => undefined}
          describe={describe}
          range={{ anchor: at, focus: at }}
          onRange={({ focus }) => { setRow(focus.row); onDay(focus.col); }}
          editing={null}
          onEdit={() => undefined}
          onCommit={() => undefined}
          onKey={() => false}
        />
      </RecordDays>
    </section>
  );
}

/** What the month's marks mean, each beside the mark itself. */
export function MeMonthKey() {
  const items: readonly [ReactNode, string][] = [
    [<GridCellBadge key="g" tone="dot">{DOT}</GridCellBadge>, t("me.attendance.desk.key.normal")],
    [<GridCellBadge key="g" tone="overtime">{APPROVED}</GridCellBadge>, t("me.attendance.desk.key.approved")],
    [<GridCellBadge key="g" tone="unapproved">{WAITING}</GridCellBadge>, t("me.attendance.desk.waiting")],
    [<OvertimeBadge key="g" mark={{ tone: "refused", text: compactHours(60) }} />, t("me.attendance.desk.key.refused")],
    [<GridCellBadge key="g" tone="holiday">{t("attendance.monthConsole.grid.badge.holidayWork")}</GridCellBadge>, t("me.attendance.desk.key.holidayWork")],
    [<GridCellBadge key="g" tone="blocking">{FIX}</GridCellBadge>, t("attendance.exception.OPEN")],
    [UNCOUNTED, t("me.attendance.desk.state.UNCOUNTED")],
    [<GridCellBadge key="g" tone="half">{t("leave.type.halfMark")}</GridCellBadge>, t("leave.type.half")],
    [t("me.attendance.desk.shift.day"), t("me.attendance.desk.key.day")],
    [t("me.attendance.desk.shift.night"), t("me.attendance.desk.key.night")],
    [t("me.attendance.desk.shift.holiday"), t("me.attendance.desk.key.holidayShift")],
  ];
  return <RecordMarkKey items={items.map(([mark, text]) => ({ key: text, mark, text }))} />;
}

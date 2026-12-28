// SPDX-License-Identifier: LicenseRef-Proprietary
import { useRef, type KeyboardEvent } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { halfLeaveText } from "../../../lib/labels";
import { QueryState } from "../../../lib/react/query-state";
import { Band } from "../../../ui/band/band";
import { SectionHead } from "../../../ui/card/section-head";
import { addDays } from "../../../ui/date/days";
import { EmptyState } from "../../../ui/empty-state";
import { StatRow } from "../../../ui/key-value/key-value";
import { Table, type Column } from "../../../ui/table";
import { TimeField } from "../../../ui/time-field/time-field";
import { dayBoardQuery, type DayBoard } from "../api";
import { parseClock } from "../domain/minutes";
import { dueShift, onDuty, type DutyGroup, type OnDuty } from "../domain/moment";
import { monthOf } from "../domain/month";
import { dateText, recordedText, refusalText, spanText } from "../present";
import s from "./attendance-console.module.css";

/** The time whose people the day shows. It is taken on Enter or when the field is left, never mid-typing; emptied, the whole day shows again. */
export function MomentField({ value, onChange }: { value: string | undefined; onChange: (time: string | undefined) => void }) {
  const typed = useRef(value ?? "");
  const take = () => {
    const time = typed.current || undefined;
    if (time !== value && (!time || parseClock(time) !== null)) onChange(time);
  };
  return (
    <label className={`t-xs muted ${s.moment}`}>
      {t("attendanceOverview.moment.field")}
      <TimeField
        value={value ?? ""}
        onChange={time => { typed.current = time; }}
        onBlur={() => take()}
        onKeyDown={(e: KeyboardEvent) => { if (e.key === "Enter" && !e.nativeEvent.isComposing) take(); }}
      />
    </label>
  );
}

const hours = ({ row: { day }, before }: OnDuty) => {
  const { entry } = day, shift = dueShift(day);
  const text = (entry && entry.kind !== "DECLARED" && recordedText(entry)) || (shift ? spanText(shift) : "");
  return before ? t("attendanceOverview.moment.before", { hours: text }) : text;
};

const person: Column<OnDuty> = {
  header: t("attendanceRecords.board.person"), rowHeader: true,
  cell: ({ row }) => <><Link from="/attendance" to="." search={x => ({ ...x, month: monthOf(row.day.date), person: row.employee_id })}>{row.name}</Link> <bdi className="muted num">{row.employee_number}</bdi></>,
};

/** The people at work at one moment of the day, by workplace: the day's own shifts and the ones of the night before that still run. */
export function DayMoment({ board, time, wp, entityId }: { board: DayBoard; time: string; wp?: string; entityId?: string }) {
  const before = useQuery(dayBoardQuery(addDays(board.date, -1), wp, undefined, undefined, undefined, "all", undefined, entityId));
  return (
    <div className={s.dayMain}>
      <Band as="section" edge="none" inset className={s.dayGroups} aria-label={t("attendanceOverview.moment.total", { time })}>
        {/* A count without the night before would be too low, so it waits for both days. */}
        <QueryState q={before} own={refusalText} layout="list">
          {yesterday => <Duty groups={onDuty(board, yesterday, parseClock(time) ?? 0)} date={board.date} time={time} />}
        </QueryState>
      </Band>
    </div>
  );
}

function Duty({ groups, date, time }: { groups: DutyGroup[]; date: string; time: string }) {
  if (!groups.length) return <EmptyState title={t("attendanceOverview.moment.nobody", { time })} reason={dateText(date)} />;
  const total = groups.reduce((n, g) => n + g.people.length, 0);
  return (
    <>
      {groups.length > 1 && <StatRow label={t("attendanceOverview.moment.total", { time })} items={[{ key: "total", label: t("attendanceOverview.moment.total", { time }), value: t("attendance.people", { count: total }) }]} />}
      {groups.map(g => {
        const name = g.away ? t(`attendanceRecords.entry.${g.away}`) : g.name || t("home.inbox.reason.unplaced");
        return (
          <section key={g.id} className={s.groupSection}>
            <SectionHead>{name} {t("attendance.people", { count: g.people.length })}</SectionHead>
            <Table
              label={name}
              rows={g.people}
              rowId={p => p.row.employee_id}
              columns={[
                person,
                ...(g.people.some(p => p.unit) ? [{ header: t(g.away ? "attendance.col.workplace" : "attendance.level.DEPARTMENT"), cell: (p: OnDuty) => p.unit }] : []),
                { header: t("attendanceRecords.board.time"), cell: p => [hours(p), ...(p.row.day.half_leave ?? []).map(halfLeaveText), p.resting && t("attendanceOverview.interval.BREAK")].filter(Boolean).join(" · ") },
              ]}
            />
          </section>
        );
      })}
    </>
  );
}

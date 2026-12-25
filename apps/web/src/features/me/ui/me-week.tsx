// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { t } from "@console/i18n";
import { fmtDateShortWeekday, fmtMinutes } from "@console/i18n/format";
import { Meter } from "../../../ui/meter/meter";
import { MeterLegend, type MeterLegendItem } from "../../../ui/meter/meter-legend";
import { PaneHead } from "../../../ui/pane-grid/pane-grid";
import { RecordDays, RecordMeterBand, RecordTicks } from "../../../ui/patterns/record-days-parts";
import { GroupedTable, type Column } from "../../../ui/table-grouped";
import { dayState, isRestDay, refusedByDate, scheduledMinutes, weekBar, type OwnDay, type OwnMonth, type OwnWeek } from "../domain/own-month";
import { isoMondayOf } from "../domain/week";
import { clockedText, clockText, leftOutText, overtimeOf, planText, stateText, uncountedText } from "../present";
import { OvertimeBadge } from "./overtime-badge";
import s from "./me.module.css";

const BAR = "me-attendance-week-limit";
const WEEK = "me-attendance-week";

/** The chosen week against the statutory limit, an hour a cell: worked, still planned, past the standard, and left. */
export function MeWeekBar({ week, range }: { week: OwnWeek; range: string }) {
  const { worked_minutes: worked, projected_minutes: projected, standard_minutes: standard, limit_minutes: limit } = week;
  if (limit === undefined) return null;
  const bar = weekBar(week);
  const standardText = fmtMinutes(standard);
  const parts: (MeterLegendItem & { minutes?: number; label: string })[] = [
    { key: "worked", swatch: "used", label: t("me.attendance.desk.limit.worked", { time: fmtMinutes(worked) }) },
    { key: "toStandard", swatch: "pending", minutes: bar.toStandard, label: t("me.attendance.desk.limit.toStandard", { standard: standardText, time: fmtMinutes(bar.toStandard) }) },
    { key: "over", swatch: "over", minutes: bar.over, strong: true, label: t("me.attendance.desk.limit.over", { standard: standardText, time: fmtMinutes(bar.over) }) },
    // Nobody knows what is left while a day is missing from the sum.
    { key: "left", swatch: "rest", minutes: bar.left, label: uncountedText(week) ?? t("me.attendance.desk.limit.left", { time: fmtMinutes(bar.left) }) },
  ];
  const legend = parts.filter(part => part.minutes !== 0);
  const title = t("me.attendance.desk.limit.title", { hours: limit / 60 });
  return (
    <section aria-labelledby={BAR}>
      <PaneHead titleId={BAR} title={title} meta={limit % 60 === 0 ? `${range} · ${t("me.attendance.desk.limit.cell")}` : range} />
      <RecordMeterBand>
        <Meter value={worked} pending={projected - worked} max={limit} cells={Math.ceil(limit / 60)} warnFrom={standard} label={title} valueText={legend.map(part => part.label).join(", ")} />
        <RecordTicks
          start={0}
          threshold={{ percent: (standard / limit) * 100, label: t("me.attendance.desk.limit.standard", { time: standardText }) }}
          end={t("me.attendance.desk.limit.statutory", { time: fmtMinutes(limit) })}
        />
        <MeterLegend items={legend} />
      </RecordMeterBand>
    </section>
  );
}

/** The chosen week day by day: what was planned, recorded and counted. */
export function MeWeekTable({ data, week, title, range, today, day: chosen, onDay }: { data: OwnMonth; week: OwnWeek; title: string; range: string; today: string; day: string; onDay: (date: string) => void }) {
  const refused = refusedByDate(data);
  const days = data.days.filter(d => isoMondayOf(d.date) === week.week_start);
  const clocked = ({ entry, clock }: OwnDay): { in?: number; out?: number } => {
    if (entry?.kind === "TIMES") return { in: entry.segments[0]?.start, out: entry.segments.at(-1)?.end };
    return { in: entry?.kind === "CLOCK_IN_ONLY" ? entry.segments[0]?.start : clock?.in_minutes, out: clock?.out_minutes };
  };
  const time = (minutes: number | undefined) => (minutes === undefined ? "—" : clockText(minutes));
  const over = (value: ReactNode, below: string | undefined) => (below ? <>{value}<br />{below}</> : value);
  const columns: Column<OwnDay>[] = [
    { header: t("me.attendance.schedule.col.date"), type: "date", emphasis: "strong", cell: d => fmtDateShortWeekday(d.date) },
    { header: t("me.attendance.desk.month.plan"), type: "text", cell: d => planText(d) },
    { header: t("me.attendance.desk.week.in"), type: "time", cell: d => over(time(clocked(d).in), clockedText(d, "in_minutes")) },
    { header: t("me.attendance.desk.week.out"), type: "time", cell: d => over(time(clocked(d).out), clockedText(d, "out_minutes")) },
    {
      header: t("me.attendance.desk.week.worked"),
      type: "duration",
      cell: d => (d.worked_minutes !== undefined ? fmtMinutes(d.worked_minutes)
        : d.expected_minutes > 0 ? <span className="muted">{t("me.attendance.desk.planned", { time: fmtMinutes(d.expected_minutes) })}</span>
        : "—"),
    },
    {
      header: t("me.attendance.desk.week.overtime"),
      type: "status",
      cell: d => (
        <span className={s.sectionTools}>
          {overtimeOf(d, refused.get(d.date) ?? 0).map(o => <span key={o.tone} className={s.sectionTools}><OvertimeBadge mark={o} />{o.word}</span>)}
        </span>
      ),
    },
    { header: t("me.attendance.records.col.state"), type: "status", cell: d => { const state = dayState(d); return state ? over(stateText(state), leftOutText(d)) : "—"; } },
  ];
  const overtime = days.reduce((n, d) => n + d.approved_minutes + d.planned_overtime_minutes, 0);
  return (
    <section aria-labelledby={WEEK}>
      <PaneHead titleId={WEEK} title={title} meta={title === range ? undefined : range} />
      <RecordDays>
        <GroupedTable
          label={title}
          density="compact"
          scrollLayout="auto"
          rows={days}
          rowId={d => d.date}
          rowAttrs={d => ({ "data-rest": isRestDay(d) ? "" : undefined, "data-today": d.date === today ? "" : undefined })}
          selected={chosen}
          onSelect={onDay}
          columns={columns}
          footerRow={{
            key: "total",
            cells: [
              { key: "label", emphasis: "strong", content: t("me.attendance.desk.week.total") },
              { key: "standard", span: 2, content: t("me.attendance.desk.week.scheduled", { time: fmtMinutes(scheduledMinutes(days)) }) },
              { key: "worked", span: 2, type: "duration", emphasis: "strong", content: [t("me.attendance.desk.week.totalValue", { worked: fmtMinutes(week.worked_minutes), projected: fmtMinutes(week.projected_minutes) }), uncountedText(week)].filter(Boolean).join(" · ") },
              { key: "overtime", emphasis: "strong", span: 2, content: overtime > 0 ? fmtMinutes(overtime) : "" },
            ],
          }}
        />
      </RecordDays>
    </section>
  );
}

// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtMinutes, fmtMonth, fmtWeekday } from "@console/i18n/format";
import type { ReadState } from "../../../lib/react/query-view";
import { QueryState } from "../../../lib/react/query-state";
import { Chip } from "../../../ui/chip";
import { EmptyState } from "../../../ui/empty-state";
import { StatRow, type StatRowItem } from "../../../ui/key-value/key-value";
import { Skeleton } from "../../../ui/skeleton/skeleton";
import { Table, type Column } from "../../../ui/table";
import { dayGroups, dayLines, dayState, isRestDay, monthFigures, refusedByDate, type DayLine, type OwnDay, type OwnMonth } from "../domain/own-month";
import { isoMondayOf } from "../domain/week";
import { entryText, overtimeOf, planText, shortSpanText, stateText, uncountedText, workedText } from "../present";
import s from "./me.module.css";

/** States the line's own columns already say: the hours, the open end, or the word for the day. */
const SAID: ReadonlySet<string> = new Set(["DONE", "PLANNED", "WORKING", "ANNUAL_LEAVE", "LEAVE_OF_ABSENCE"]);
const TONE = { unapproved: "warn", refused: "danger", overtime: undefined, holiday: undefined } as const;

const dayText = (date: string) => `${Number(date.slice(8))} ${fmtWeekday(date)}`;

/** What the day's line does not say yet: night and overtime with its decision, what is wrong with it, and what was changed. */
function notes(day: OwnDay, data: OwnMonth, refused: number) {
  const state = dayState(day);
  const recorded = day.entry || day.clock;
  // A day with no schedule and nothing recorded says so in its plan.
  const wrong = state && !SAID.has(state) && state !== day.entry?.kind && (recorded || state !== "NO_SCHEDULE") ? state : undefined;
  const reasons = new Set(data.overtime.filter(o => o.date === day.date && (o.status === "REJECTED" || o.status === "NOT_WORK")).map(o => o.reason));
  const parts = [
    wrong && <Chip key="state" tone="warn">{stateText(wrong)}</Chip>,
    day.night_minutes ? <bdi key="night">{t("attendanceOverview.interval.NIGHT")} {fmtMinutes(day.night_minutes)}</bdi> : undefined,
    ...overtimeOf(day, refused).map(({ tone, word, minutes }) => (
      <div key={tone} className={s.sectionTools}>
        <bdi>{t(isRestDay(day) ? "me.attendance.desk.key.holidayWork" : "attendanceOverview.interval.OVERTIME")} {fmtMinutes(minutes)}</bdi>
        {TONE[tone] ? <Chip tone={TONE[tone]}>{word}</Chip> : <bdi>{word}</bdi>}
      </div>
    )),
    ...[...reasons].map(reason => reason && <bdi key={reason}>{t("me.attendance.desk.decisions.reason", { reason })}</bdi>),
    ...data.corrections.filter(c => c.date === day.date).flatMap(c => [
      <bdi key={c.corrected_at}>
        {t(c.after ? "me.attendance.desk.decisions.corrected" : "me.attendance.desk.decisions.removed")}{" "}
        {c.before && c.after ? t("me.attendance.desk.decisions.change", { before: entryText(c.before), after: entryText(c.after) }) : c.before && entryText(c.before)}
      </bdi>,
      c.reason && <bdi key={`${c.corrected_at}-reason`}>{t("me.attendance.desk.decisions.reason", { reason: c.reason })}</bdi>,
    ]),
  ].filter(Boolean);
  return parts.length > 0 ? <div className={s.dayNotes}>{parts}</div> : undefined;
}

/** My days in one list, planned beside worked: the whole month with what was decided, or the one week asked for in a line a day. */
export function MeDays({ data, today, week }: { data: OwnMonth; today: string; week?: string }) {
  const days = data.days.filter(d => (week ? isoMondayOf(d.date) === week : d.date.startsWith(data.month)));
  if (days.length === 0) return <EmptyState compact title={t("me.attendance.desk.noDays")} reason={null} />;
  const refused = refusedByDate(data);
  const columns: Column<DayLine>[] = [
    {
      header: t("me.attendance.schedule.col.date"),
      emphasis: "strong",
      cell: ({ day, to }) => (to ? `${Number(day.date.slice(8))}–${Number(to.slice(8))}` : week && day.date === today ? t("me.attendance.days.today") : dayText(day.date)),
    },
    { header: t("me.attendance.desk.month.plan"), cell: ({ day }) => planText(day, shortSpanText) },
    { header: t("me.attendance.desk.month.record"), emphasis: "strong", cell: ({ day }) => workedText(day) },
    { header: t("me.attendance.desk.week.worked"), type: "duration", cell: ({ day }) => (day.worked_minutes ? fmtMinutes(day.worked_minutes) : "") },
  ];
  const table = {
    label: t("me.attendance.desk.month.title", { month: fmtMonth(data.month) }),
    columns,
    mobileLayout: "rows",
    tableClassName: s.days,
    rowId: ({ day }: DayLine) => day.date,
    rowAttrs: ({ day }: DayLine) => ({ "data-rest": isRestDay(day) ? "" : undefined }),
    detail: week ? undefined : ({ day }: DayLine) => notes(day, data, refused.get(day.date) ?? 0),
  } as const;
  const groups = week ? undefined : dayGroups(days, today);
  if (!groups) return <Table {...table} rows={dayLines(days)} />;
  return <Table {...table} rows={[]} groups={groups.map(g => ({ id: g.id, header: t(`me.attendance.days.${g.id}`), rows: g.lines }))} />;
}

/** The two that may carry a note stand side by side, so the strip grows by one line at most. */
const FIGURES = [
  ["minutes", "me.attendance.desk.week.worked"],
  ["approved", "me.attendance.desk.week.overtime"],
  ["days", "me.attendance.days.worked"],
  ["night", "attendanceOverview.interval.NIGHT"],
] as const;

function MonthFigures({ data, today }: { data?: OwnMonth; today: string }) {
  const sums = data && monthFigures(data, today);
  const items = FIGURES.map(([key, label]): StatRowItem => {
    // An empty line of text holds the figure's own height.
    if (!sums) return { key, label: t(label), value: "\u00a0" };
    const waiting = key === "approved" && sums.waiting > 0;
    return {
      key,
      label: t(label),
      value: key === "days" ? t("me.attendance.schedule.daysValue", { count: sums.days }) : fmtMinutes(sums[key]),
      tone: waiting ? "warn" : undefined,
      meta: waiting ? `${t("me.attendance.desk.status.WAITING")} ${fmtMinutes(sums.waiting)}` : key === "minutes" ? uncountedText({ uncounted_days: sums.uncounted }) : undefined,
    };
  });
  return <div className={s.figures}><StatRow label={t("me.attendance.stripLabel")} items={items} /></div>;
}

/** My month on a phone: its figures, then its days. Both keep their shape while the month is read. */
export function MeMonth({ q, today }: { q: ReadState<OwnMonth>; today: string }) {
  return (
    <QueryState
      q={q}
      loading={<><MonthFigures today={today} /><Skeleton label={t("common.loading")} bones={Array.from({ length: 8 }, () => "row" as const)} /></>}
    >
      {data => <>{data.days.length > 0 && <MonthFigures data={data} today={today} />}<MeDays data={data} today={today} /></>}
    </QueryState>
  );
}

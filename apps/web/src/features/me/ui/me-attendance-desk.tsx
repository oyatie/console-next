// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState, type ComponentProps } from "react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { CalendarDays } from "lucide-react";
import { t } from "@console/i18n";
import { fmtDateShortWeekday, fmtMinutes, fmtMonth, fmtTimeKst } from "@console/i18n/format";
import { todayKst } from "../../../lib/pure/today";
import { readGroup, type ReadState } from "../../../lib/react/query-view";
import { buttonClass } from "../../../ui/button/button-class";
import { addDays } from "../../../ui/date/days";
import { EmptyState } from "../../../ui/empty-state";
import { StatRow, type StatRowItem } from "../../../ui/key-value/key-value";
import { RecordPattern } from "../../../ui/patterns/record";
import { PeriodStepper } from "../../../ui/period-stepper";
import { myAttendanceExceptionsQuery, myAttendanceMonthQuery, myAttendanceRecordsQuery, type OwnAttendanceRecord } from "../api";
import { dayState, monthFigures, monthOfWeek, weekShown, type OwnDay, type OwnMonth, type OwnWeek } from "../domain/own-month";
import { isoMondayOf, type OpenShift } from "../domain/week";
import { clockText, planText, stateText, uncountedText } from "../present";
import { ClockButton } from "./clock-button";
import { ClockOutcome } from "./clock-outcome";
import type { MeAttendanceSearch } from "./me-attendance-page";
import { MeClocks, MeDecisions } from "./me-decisions";
import { MeMonthGrid, MeMonthKey } from "./me-month-grid";
import { MeWeekBar, MeWeekTable } from "./me-week";
import { useClock } from "./use-clock";
import s from "./me.module.css";

/** My month on a desktop: today, the chosen week against its limits, the month's grid, and what was decided about my days. */
export function MeAttendanceDesk({ me, linked, head, search, go }: {
  me: ReadState;
  linked: boolean;
  head: ComponentProps<typeof RecordPattern>["head"];
  search: MeAttendanceSearch;
  go: (search: MeAttendanceSearch) => void;
}) {
  const today = todayKst();
  const thisMonth = today.slice(0, 7);
  const asked = search.month ?? thisMonth;
  const askedWeek = weekShown(asked, search.week, today);
  const monthRead = useQuery({ ...myAttendanceMonthQuery(asked), placeholderData: keepPreviousData, enabled: linked });
  const todayRead = useQuery({ ...myAttendanceMonthQuery(thisMonth), enabled: linked });
  const records = useQuery({ ...myAttendanceRecordsQuery(), enabled: linked });
  const exceptions = useQuery({ ...myAttendanceExceptionsQuery(asked), placeholderData: keepPreviousData, enabled: linked });
  const clock = useClock(records);
  const [picked, setPicked] = useState(today);

  const primary = readGroup(linked ? [monthRead, records, exceptions] : [me]);
  // The day the grid stands on: the picked one while its week is shown, else the week's first day of this month.
  const inWeek = [0, 1, 2, 3, 4, 5, 6].map(n => addDays(askedWeek, n)).filter(date => date.startsWith(asked));
  const latest = { month: asked, week: askedWeek, day: inWeek.includes(picked) ? picked : inWeek[0]!, data: monthRead.data, found: exceptions.data };
  // The month on screen stays whole, its week and its day with it, until both reads of the one asked for are there.
  const [drawn, setDrawn] = useState(latest);
  if (!primary.isPlaceholderData && (Object.keys(latest) as (keyof typeof latest)[]).some(key => latest[key] !== drawn[key])) setDrawn(latest);
  const { month, week, day, data, found } = primary.isPlaceholderData ? drawn : latest;
  const placed = data && data.days.length > 0 ? data : undefined;
  const shown = placed?.weeks.find(w => w.week_start === week);
  const range = `${fmtDateShortWeekday(week)} – ${fmtDateShortWeekday(addDays(week, 6))}`;
  const title = week === isoMondayOf(today) ? t("attendance.period.thisWeek") : range;

  const openWeek = (next: string) => go({ week: next, month: monthOfWeek(next, asked) });
  const pick = (date: string) => {
    setPicked(date);
    // The day's own month, so a day of the neighbouring one in this week is the day chosen.
    if (isoMondayOf(date) !== week || !date.startsWith(month)) go({ week: isoMondayOf(date), month: date.slice(0, 7) });
  };

  return (
    <RecordPattern
      q={primary}
      head={{
        ...head,
        filters: (
          <div className={s.filters}>
            <PeriodStepper unit="month" variant="boxed" showCurrent={false} value={asked} onChange={next => go({ month: next })} />
            <PeriodStepper unit="week" variant="boxed" showCurrent={false} value={askedWeek} onChange={next => openWeek(isoMondayOf(next))} />
          </div>
        ),
        steadyTools: true,
        tools: linked ? (
          <div className={s.sectionTools}>
            <Link to="/leave" className={buttonClass("secondary")}><CalendarDays size={14} aria-hidden="true" />{t("me.desk.links.leave")}</Link>
            <ClockButton clock={clock} />
          </div>
        ) : undefined,
      }}
      notes={<ClockOutcome clock={clock} />}
      summary={data && <StatRow label={t("me.attendance.stripLabel")} items={[todayItem(todayRead.data?.days ?? [], records.data?.items[0], records.data?.open_shift, today), ...figures(data, shown, title, today)]} />}
      sections={placed ? (
        <>
          {shown && <MeWeekBar week={shown} range={range} />}
          <MeMonthGrid data={placed} today={today} day={day} onDay={pick} />
          {shown && <MeWeekTable data={placed} week={shown} title={title} range={range} today={today} day={day} onDay={pick} />}
          <MeMonthKey />
        </>
      ) : (
        <EmptyState title={t("me.attendance.desk.noDays")} reason={null} />
      )}
      spine={(
        <>
          {data && <MeDecisions data={data} exceptions={found?.items ?? []} />}
          {records.data && records.data.items.length > 0 && <MeClocks records={records.data.items} shift={records.data.open_shift} />}
        </>
      )}
      statusSegments={
        primary.data
          ? [
              { id: "month", content: t("me.attendance.status.month", { month }) },
              { id: "week", content: t("me.attendance.status.week", { week }) },
              { id: "records", tone: "strong", content: t("me.attendance.status.records", { count: records.data?.items.length ?? 0 }) },
            ]
          : undefined
      }
    />
  );
}

/** Now: the shift still open, from the day it began on; else the latest clock record of today, or what is recorded or planned for it. */
function todayItem(days: readonly OwnDay[], latest: OwnAttendanceRecord | undefined, shift: OpenShift | undefined, today: string): StatRowItem {
  const open = shift?.next === "CLOCK_OUT" || (shift?.missing_out && shift.work_date === today) ? shift : undefined;
  const date = open?.work_date ?? today;
  const day = days.find(d => d.date === date);
  const label = t(date === today ? "me.attendance.desk.today" : "me.attendance.desk.shiftOf", { date: fmtDateShortWeekday(date) });
  if (latest && (open || (latest.work_date === today && !shift))) {
    return {
      key: "today",
      label,
      value: open?.missing_out ? stateText("MISSING_OUT") : t(`me.attendance.recordState.${latest.state_after}`),
      tone: open?.missing_out ? "warn" : undefined,
      meta: [day && date !== today && planText(day), `${t(`me.attendance.recordKind.${latest.kind}`)} ${fmtTimeKst(latest.occurred_at)}`].filter(Boolean).join(" · "),
    };
  }
  if (!day) return { key: "today", label, value: t("me.attendance.desk.noClock") };
  const from = day.entry?.segments[0]?.start;
  if (day.entry) return { key: "today", label, value: stateText(dayState(day) ?? "DONE"), meta: from === undefined ? undefined : `${t("me.attendance.desk.week.in")} ${clockText(from)}` };
  const owed = !day.off_work && day.plan.kind === "WORK";
  return { key: "today", label, value: owed ? t("me.attendance.desk.noClock") : planText(day), meta: owed ? planText(day) : undefined };
}

const WEEK_TONE = { OK: undefined, WARN: "warn", DANGER: "danger", UNKNOWN: "muted" } as const;

function figures(data: OwnMonth, week: OwnWeek | undefined, title: string, today: string): StatRowItem[] {
  const month = fmtMonth(data.month, "name");
  const sums = monthFigures(data, today);
  const join = (...parts: (string | false | undefined)[]) => parts.filter(Boolean).join(" · ") || undefined;
  // A day not counted yet is missing from the week's sums, so they say so instead of what is left.
  const uncounted = uncountedText(week);
  const limit = week?.limit_minutes;
  const toLimit = week && limit !== undefined ? limit - week.projected_minutes : undefined;
  return [
    {
      key: "worked",
      label: t("me.attendance.desk.weekWorked", { week: title }),
      value: week ? fmtMinutes(week.worked_minutes) : "—",
      meta: uncounted,
    },
    {
      key: "projected",
      label: t("me.attendance.week52.projected"),
      value: week ? fmtMinutes(week.projected_minutes) : "—",
      tone: week ? WEEK_TONE[week.tone] : undefined,
      meta: !week ? undefined
        : toLimit === undefined ? t("attendance.overtime.UNKNOWN")
        : toLimit < 0 ? join(t("me.attendance.desk.pastLimit", { limit: fmtMinutes(limit), over: fmtMinutes(-toLimit) }), uncounted)
        : uncounted || t("me.attendance.desk.toLimit", { limit: fmtMinutes(limit), left: fmtMinutes(toLimit) }),
    },
    {
      key: "scheduled",
      label: t("me.attendance.desk.scheduled", { month }),
      value: t("me.attendance.schedule.daysValue", { count: sums.scheduled }),
      meta: join(sums.elapsed > 0 && sums.elapsed < sums.scheduled && t("me.attendance.desk.elapsed", { count: sums.elapsed })),
    },
    {
      key: "approved",
      label: t("me.attendance.desk.approved", { month }),
      value: fmtMinutes(sums.approved),
      meta: join(
        sums.planned > 0 && t("me.attendance.desk.planned", { time: fmtMinutes(sums.planned) }),
        sums.plannedOnRestDays > 0 && t("me.attendance.desk.plannedOnRestDays", { time: fmtMinutes(sums.plannedOnRestDays) }),
      ),
    },
    {
      key: "waiting",
      label: t("me.attendance.desk.waiting"),
      value: fmtMinutes(sums.waiting),
      tone: sums.waiting > 0 ? "warn" : undefined,
      meta: join(sums.refused > 0 && t("me.attendance.desk.refusedCount", { count: sums.refused })),
    },
  ];
}

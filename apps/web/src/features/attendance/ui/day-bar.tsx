import type { ReactNode } from "react";
import type { Day } from "../api";
import { ShiftBar, ShiftBarGroup } from "../../../ui/shift-bar/shift-bar";
import { withoutBreaks, scheduledSpans } from "../domain/day";
import { t } from "@console/i18n";
import { codeText, halfLeaveText } from "../../../lib/labels";
import { minuteKst, todayKst } from "../../../lib/pure/today";
import { clockText, recordedText, spanText } from "../present";
import s from "./records.module.css";

/** Translate saved day spans for the shared bar; totals remain server-owned. */
function tracks(day: Day) {
  const shift = day.plan.kind === "WORK" || day.plan.holiday_work ? day.plan.shift : undefined;
  const plan = day.plan.kind === "WORK" ? scheduledSpans(shift) : [];
  const rec = day.entry?.kind === "TIMES" ? day.entry.segments : [];
  const start = day.entry?.kind === "CLOCK_IN_ONLY" ? day.entry.segments[0]?.start : undefined;
  // Nobody can say until when somebody stayed who left on a past day without a record of it.
  const open = start === undefined ? undefined : { start, end: day.date === todayKst() ? Math.max(start, minuteKst()) : start };
  // Without interval judgments, a confirmed non-work total cannot locate the paid spans.
  const recognised = day.intervals ? day.intervals.filter(i => i.recognised) : day.recognition.not_work ? [] : withoutBreaks(rec, shift?.breaks ?? []);
  return { scheduled: plan, recorded: rec, recognised, open };
}

export function DayBars({ days, labels, scaled, children }: { days: readonly Day[]; labels: readonly string[]; scaled?: boolean; children: ReactNode }) {
  return <ShiftBarGroup rows={days.map((day, i) => ({ label: labels[i] ?? day.date, ...tracks(day) }))} formatTime={clockText} scaled={scaled}>{children}</ShiftBarGroup>;
}

export function DayBar({ day }: { day: Day }) {
  return <ShiftBar from={0} to={24 * 60} {...tracks(day)} />;
}

/** The bar with its times beside it: what was scheduled, or why nothing was, and under it what was recorded. */
export function DayHours({ day }: { day: Day }) {
  const { kind, shift, holiday_work } = day.plan;
  const works = (kind === "WORK" || holiday_work) && shift;
  // Of a day that owes its clock-out, the mark beside it tells the clock-in.
  const recorded = day.entry && !day.marks.includes("MISSING_OUT") && recordedText(day.entry);
  return (
    <div className={s.hours}>
      <DayBar day={day} />
      <dl className="t-xs num">
        {/* Where a schedule is missing, the row's own mark says so. */}
        {!day.marks.includes("NO_SCHEDULE") && <Line name={t("uiShiftBar.scheduled")}>
          {day.off_work ? codeText(`attendanceRecords.offWork.${day.off_work}`, day.off_work)
            : works ? [spanText(shift), ...(day.half_leave ?? []).map(halfLeaveText)].join(" · ")
            : t(`attendance.dayKind.${kind}`)}
        </Line>}
        {recorded && <Line name={t("uiShiftBar.recorded")}>{recorded}</Line>}
      </dl>
    </div>
  );
}

const Line = ({ name, children }: { name: string; children: ReactNode }) => <div className={s.hoursLine}><dt className="muted">{name}</dt><dd>{children}</dd></div>;

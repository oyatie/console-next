// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useState, type ReactNode } from "react";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { Button as AriaButton, Dialog, DialogTrigger, Popover } from "react-aria-components";
import { t } from "@console/i18n";
import { fmtDate, fmtMonth } from "@console/i18n/format";
import { todayKst } from "../../lib/pure/today";
import { Button, IconButton } from "../button/button";
import { addDays, nextMonday, shiftMonth } from "../date/days";
import { LazyPart } from "../date/lazy-calendar";
import { loadPicker, prefetchPicker } from "./load-picker";
import s from "./period-stepper.module.css";

const PeriodPicker = lazy(() => loadPicker().then(m => ({ default: m.PeriodPicker })));

const labels = {
  day: ["attendanceRecords.toolbar.prevDay", "attendanceRecords.toolbar.nextDay", "uiDate.today"],
  week: ["attendance.week.prev", "attendance.week.next", "attendance.period.thisWeek"],
  month: ["attendanceRecords.toolbar.prevMonth", "attendanceRecords.toolbar.nextMonth", "attendance.period.thisMonth"],
  year: ["attendanceHolidays.year.prev", "attendanceHolidays.year.next", "attendance.period.thisYear"],
} as const;

/** Calendar granularity stepped by PeriodStepper. */
export type PeriodUnit = keyof typeof labels;

export type PeriodStepperProps = {
  /** Calendar granularity stepped by prev/next and current-period jump. */
  unit: PeriodUnit;
  /** Current business period (`YYYY-MM-DD`, `YYYY-MM`, or `YYYY`). */
  value: string;
  /** Called with the shifted or current ISO period string. */
  onChange: (value: string) => void;
  /** Visual chrome: `plain` (inline chevrons) or `boxed` (unified bordered control). */
  variant?: "plain" | "boxed";
  /** Show the quick-jump button (`today` / `this week` / `this month` / `this year`). */
  showCurrent?: boolean;
  /** The oldest period there is, in the form of `value`: neither the arrows nor the picker go before it. */
  min?: string;
  /** The latest period there is, in the form of `value`. */
  max?: string;
  /** Accessible group label override (defaults to `attendance.period.label`). */
  label?: string;
  /** A date field in place of the reading, for a day many steps away. The reading stands there until its script has loaded. */
  field?: ReactNode;
};

/** Controlled business period: arrows for the one beside it, a press on the period itself for any other. Callers retain their own scope, URL and unsaved-change behaviour. */
export function PeriodStepper({
  unit,
  value,
  onChange,
  variant = "plain",
  showCurrent = true,
  min,
  max,
  label,
  field,
}: PeriodStepperProps) {
  const [open, setOpen] = useState(false);
  const today = todayKst();
  const current = unit === "month" ? today.slice(0, 7) : unit === "year" ? today.slice(0, 4) : today;
  const start = unit === "week" ? addDays(nextMonday(value), -7) : value;
  const text = unit === "week" ? `${fmtDate(start)} – ${fmtDate(addDays(start, 6))}`
    : unit === "month" ? fmtMonth(value)
    : unit === "year" ? t("attendanceHolidays.year", { year: value })
    : fmtDate(value, { weekday: "short" });
  const move = (step: number) => onChange(unit === "month" ? shiftMonth(value, step)
    : unit === "year" ? String(Number(value) + step)
    : addDays(value, step * (unit === "week" ? 7 : 1)));

  const name = label ?? t("attendance.period.label");
  const pick = (next: string) => {
    setOpen(false);
    if (next !== value) onChange(next);
  };
  const reading = <strong className={s.text}>{text}</strong>;

  return (
    <div className={s.controls} role="group" aria-label={name}>
      <div className={s.stepper} data-variant={variant}>
        <IconButton size="sm" className={s.stepBtn} label={t(labels[unit][0])} disabled={min !== undefined && value <= min} onClick={() => move(-1)}>
          <ChevronLeft size={16} aria-hidden />
        </IconButton>
        {field ? <div className={s.date}><Suspense fallback={reading}>{field}</Suspense></div> : (
          <DialogTrigger isOpen={open} onOpenChange={setOpen}>
            <AriaButton type="button" className={s.period} onHoverStart={() => prefetchPicker(unit === "day" || unit === "week")}>{reading}</AriaButton>
            <Popover className={s.pop} placement="bottom">
              <Dialog aria-label={name} className={s.dialog}><LazyPart failed={t("uiDate.period.failed")}><PeriodPicker unit={unit} value={value} current={current} min={min} max={max} onPick={pick} /></LazyPart></Dialog>
            </Popover>
          </DialogTrigger>
        )}
        <IconButton size="sm" className={s.stepBtn} label={t(labels[unit][1])} disabled={max !== undefined && value >= max} onClick={() => move(1)}>
          <ChevronRight size={16} aria-hidden />
        </IconButton>
      </div>
      {showCurrent && (
        <Button size="sm" variant="ghost" onClick={() => onChange(current)}>
          {t(labels[unit][2])}
        </Button>
      )}
    </div>
  );
}

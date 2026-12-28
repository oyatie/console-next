// SPDX-License-Identifier: LicenseRef-Proprietary
import { useId, useState } from "react";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { t } from "@console/i18n";
import { fmtDateInput, fmtMonth } from "@console/i18n/format";
import { focusOnce } from "../../lib/react/focus-once";
import { IconButton } from "../button/button";
import { inBounds, parseTyped } from "../date/days";
import { typedProblem } from "../date/date-text";
import { LazyCalendar } from "../date/lazy-calendar";
import { TextInput } from "../field/text-input";
import s from "./period-picker.module.css";

type PickProps = { value: string; current: string; min?: string; max?: string; onPick: (value: string) => void };

/** A touch keyboard would cover the calendar, so only a pointer that comes with a real keyboard starts in the field. */
const typesFirst = () => matchMedia("(pointer: fine)").matches;
const NOTHING: ReadonlySet<string> = new Set();

/** Any day: typed and confirmed with Enter, or pressed in the calendar. */
function DayPick({ value, min, max, onPick }: PickProps) {
  const problemId = useId();
  const [text, setText] = useState(() => fmtDateInput(value));
  const [problem, setProblem] = useState<string | null>(null);
  const [typing] = useState(typesFirst);
  const enter = () => {
    const typed = parseTyped(text);
    if ("date" in typed && inBounds(typed.date, min, max)) return onPick(typed.date);
    setProblem("date" in typed ? t("uiDate.outOfRange") : typedProblem(typed) ?? t("uiDate.bad.format"));
  };
  return (
    <div className={s.pick}>
      <TextInput
        ref={typing ? el => { if (el && !el.dataset.focused) { focusOnce(el); el.select(); } } : undefined}
        aria-label={t("uiDate.calendar.label")}
        aria-invalid={problem ? true : undefined}
        aria-describedby={problem ? problemId : undefined}
        autoComplete="off"
        enterKeyHint="go"
        placeholder={t("uiDate.placeholder")}
        value={text}
        onChange={e => { setText(e.target.value); setProblem(null); }}
        onKeyDown={e => { if (e.key === "Enter" && !(e.nativeEvent.isComposing || e.keyCode === 229)) { e.preventDefault(); enter(); } }}
      />
      {problem && <div id={problemId} role="alert" className={s.problem}>{problem}</div>}
      <LazyCalendar takesFocus={!typing} value={value} focused={value} min={min} max={max} blocked={NOTHING} onPick={onPick} />
    </div>
  );
}

function Choices({ items, value, current, min, max, onPick }: PickProps & { items: readonly { id: string; label: string }[] }) {
  return (
    <div className={s.choices}>
      {items.map(item => (
        <button key={item.id} type="button" className={s.choice} disabled={!inBounds(item.id, min, max)}
          aria-pressed={item.id === value} aria-current={item.id === current ? "date" : undefined}
          ref={item.id === value ? focusOnce : undefined} onClick={() => onPick(item.id)}>
          {item.label}
        </button>
      ))}
    </div>
  );
}

/** Any month of any year. */
function MonthPick(props: PickProps) {
  const { min, max } = props;
  const [year, setYear] = useState(() => Number(props.value.slice(0, 4)));
  return (
    <div className={s.pick}>
      <div className={s.pickHead}>
        <IconButton size="sm" label={t("attendanceHolidays.year.prev")} disabled={min !== undefined && `${year}` <= min.slice(0, 4)} onClick={() => setYear(year - 1)}><ChevronLeft size={16} aria-hidden /></IconButton>
        <strong aria-live="polite">{t("attendanceHolidays.year", { year: String(year) })}</strong>
        <IconButton size="sm" label={t("attendanceHolidays.year.next")} disabled={max !== undefined && `${year}` >= max.slice(0, 4)} onClick={() => setYear(year + 1)}><ChevronRight size={16} aria-hidden /></IconButton>
      </div>
      <Choices {...props} items={Array.from({ length: 12 }, (_, i) => `${year}-${String(i + 1).padStart(2, "0")}`).map(id => ({ id, label: fmtMonth(id, "name") }))} />
    </div>
  );
}

/** Twelve years around the one shown: most look back. */
const YearPick = (props: PickProps) => (
  <div className={s.pick}>
    <Choices {...props} items={Array.from({ length: 12 }, (_, i) => String(Number(props.value) - 9 + i)).map(id => ({ id, label: t("attendanceHolidays.year", { year: id }) }))} />
  </div>
);

/** What opens behind the period between the arrows. */
export function PeriodPicker({ unit, ...props }: PickProps & { unit: "day" | "week" | "month" | "year" }) {
  const Pick = unit === "month" ? MonthPick : unit === "year" ? YearPick : DayPick;
  return <Pick {...props} />;
}

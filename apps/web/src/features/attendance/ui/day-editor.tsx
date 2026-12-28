import { useId, useRef, useState, type Ref } from "react";
import { Plus } from "lucide-react";
import { t } from "@console/i18n";
import { fmtMinutes } from "@console/i18n/format";
import { useAfterPress } from "../../../lib/react/after-press";
import { focusOnce } from "../../../lib/react/focus-once";
import { Button } from "../../../ui/button/button";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { Field, TextInput } from "../../../ui/field/field";
import { MAX_BREAKS, addBreak, readsAsTime, tidyDay, tooManyBreaks, toSpec, typeBreak, type DayForm } from "../domain/day-form";
import { workMinutes } from "../domain/minutes";
import type { DayKind } from "../domain/pattern";
import s from "./attendance.module.css";

const KINDS: readonly DayKind[] = ["WORK", "REST_DAY", "WEEKLY_HOLIDAY"];

/** A clock; a `start` one also takes both times at once (`9-18`). A time is called unreadable, or `wrong`, once the field is left. */
function ClockField({ label, value, start = false, required = null, placeholder, wrong = t("attendancePatterns.day.badClock"), onChange, onLeave, ref }: { label: string; value: string; start?: boolean; required?: true | null; placeholder?: string; wrong?: string; onChange: (text: string) => void; onLeave: () => void; ref?: Ref<HTMLInputElement> }) {
  const [typing, setTyping] = useState(false);
  const bad = useAfterPress(!typing && value !== "" && !readsAsTime(value, start));
  return (
    <Field label={label} required={required} error={bad ? wrong : undefined}>
      {(p) => <TextInput {...p} ref={ref} placeholder={placeholder} value={value} onChange={(e) => onChange(e.target.value)} onFocus={() => setTyping(true)} onBlur={() => (setTyping(false), onLeave())} />}
    </Field>
  );
}

/**
 * A day of a work pattern: work (start, end, breaks) with its scheduled time beside it, or day off or weekly rest day.
 * `kindLabel` names the choice, `error` is the rule this day breaks, `copy` gives the day to others in one press
 * and, while nothing was entered since, takes it back.
 */
export function DayEditor({ label, kindLabel, value, onChange, error, copy }: { label: string; kindLabel: string; value: DayForm; onChange: (d: DayForm) => void; error?: string; copy?: { label: string; run: () => void; undo?: () => void } }) {
  // The line a press added takes focus as it appears; lines the sheet opened with do not.
  const [added, setAdded] = useState<number>();
  const adder = useRef<HTMLButtonElement>(null);
  const copier = useRef<HTMLButtonElement>(null);
  const facts = useId();
  const full = value.kind === "WORK" && value.breaks.length >= MAX_BREAKS;
  const tooMany = t("attendancePatterns.day.tooManyBreaks", { max: MAX_BREAKS });
  const shift = toSpec(value)?.shift;
  const leave = () => onChange(tidyDay(value));
  const setBreak = (id: number, end: string) => onChange({ ...value, breaks: value.breaks.map((b) => (b.id === id ? { ...b, end } : b)) });
  const add = () => {
    const next = addBreak(value);
    setAdded(next.breaks.at(-1)!.id);
    onChange(next);
  };
  return (
    <div className="form" role="group" aria-label={label}>
      <ChoiceField label={kindLabel} required value={value.kind} onChange={(k) => onChange({ ...value, kind: k as DayKind })} options={KINDS.map((k) => ({ value: k, label: t(`attendance.dayKind.${k}`) }))} error={error} />
      {value.kind === "WORK" && (
        <div className={s.dayTimes}>
          <div className={s.dayInputs}>
            <ClockField label={t("attendancePatterns.day.start")} start required placeholder="9-18" value={value.start} onChange={(start) => onChange({ ...value, start })} onLeave={leave} />
            <ClockField label={t("attendancePatterns.day.end")} required value={value.end} onChange={(end) => onChange({ ...value, end })} onLeave={leave} />
          </div>
          <div className="form">
            {value.breaks.map((b, i) => (
              <div key={b.id} className={s.dayInputs}>
                <ClockField label={t("attendancePatterns.day.breakStart", { n: i + 1 })} start placeholder={value.breaks.length > 1 ? undefined : "12-13, 15-16"} wrong={tooManyBreaks(value, b.id) ? tooMany : undefined} value={b.start} onChange={(text) => onChange(typeBreak(value, b.id, text))} onLeave={leave} ref={b.id === added ? focusOnce : undefined} />
                <ClockField label={t("attendancePatterns.day.breakEnd", { n: i + 1 })} value={b.end} onChange={(text) => setBreak(b.id, text)} onLeave={leave} />
                {value.breaks.length > 1 && (
                  <Button size="sm" variant="ghost" aria-label={t("attendancePatterns.day.breakRemove", { n: i + 1 })} onClick={() => (setAdded(undefined), adder.current?.focus(), onChange({ ...value, breaks: value.breaks.filter((x) => x.id !== b.id) }))}>{t("attendancePatterns.day.breakDrop")}</Button>
                )}
              </div>
            ))}
          </div>
        </div>
      )}
      {(value.kind === "WORK" || copy) && (
        <div className="row">
          {value.kind === "WORK" && <Button ref={adder} size="sm" aria-disabled={full || undefined} aria-describedby={full ? facts : undefined} onClick={() => full || add()}><Plus size={16} aria-hidden /> {t("attendancePatterns.day.breakAdd")}</Button>}
          {copy && <Button ref={copier} size="sm" onClick={copy.run}>{copy.label}</Button>}
          {copy?.undo && <Button size="sm" variant="ghost" onClick={() => (copier.current?.focus(), copy.undo!())}>{t("attendancePatterns.day.copyUndo")}</Button>}
          {(full || shift) && <span id={facts} className="num muted">{[full && tooMany, shift && t("attendancePatterns.day.scheduled", { time: fmtMinutes(workMinutes(shift)) })].filter(Boolean).join(" · ")}</span>}
        </div>
      )}
    </div>
  );
}

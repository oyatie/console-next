// SPDX-License-Identifier: LicenseRef-Proprietary
import { useId, useState, type ReactNode } from "react";
import { t } from "@console/i18n";
import { todayKst } from "../../lib/pure/today";
import { DateInput } from "../date/date-input";
import { Marker } from "../field/field";
import {
  isReversedDateRange,
  rangePresetDisabled,
  rangePresetMatches,
  type DateRange,
  type DateRangePreset,
} from "./date-range-utils";
import s from "./date-range-picker.module.css";

export type { DateRange, DateRangePreset };

export type DateRangePickerProps = {
  /** Group legend describing the date range. */
  label: ReactNode;
  /** Accessible label for the start date input. */
  startLabel: string;
  /** Accessible label for the end date input. */
  endLabel: string;
  /** Required marker behavior (`null` omits the marker for filter bars). */
  required: boolean | null;
  /** Current ISO date pair (`YYYY-MM-DD` or `""`). */
  value: DateRange;
  /** Emits the updated ISO date pair. */
  onChange: (range: DateRange) => void;
  /** Notifies the caller when either endpoint or the ordering (`end >= start`) is invalid. */
  onInvalid?: (invalid: boolean) => void;
  /** Reference business date for opening an empty calendar. */
  today?: string;
  /** Earliest allowed ISO date. */
  min?: string;
  /** Latest allowed ISO date. */
  max?: string;
  /** Optional quick-pick range presets. */
  presets?: readonly DateRangePreset[];
  /** Optional supplementary helper line. */
  hint?: ReactNode;
  /** Caller-supplied validation error. */
  error?: ReactNode;
  /** Custom error shown when `end < start`; defaults to `uiDate.outOfRange`. */
  rangeError?: ReactNode;
  /** Disables both date inputs and all quick-pick presets. */
  disabled?: boolean;
  /** Optional container class name. */
  className?: string;
};

/**
 * Accessible ISO date range input pair (`YYYY-MM-DD`) built on `DateInput`, with explicit start/end
 * labels, built-in `end >= start` validation, and an optional quick-presets strip.
 */
export function DateRangePicker({
  label,
  startLabel,
  endLabel,
  required,
  value,
  onChange,
  onInvalid,
  today = todayKst(),
  min,
  max,
  presets,
  hint,
  error,
  rangeError,
  disabled = false,
  className,
}: DateRangePickerProps) {
  const baseId = useId();
  const startId = `${baseId}-start`;
  const endId = `${baseId}-end`;
  const hintId = `${baseId}-hint`;
  const errorId = `${baseId}-error`;
  const [badStart, setBadStart] = useState(false);
  const [badEnd, setBadEnd] = useState(false);

  const reversed = isReversedDateRange(value);
  const shownError = error ?? (reversed ? rangeError ?? t("uiDate.outOfRange") : undefined);
  const describedBy = [hint != null && hintId, shownError != null && errorId].filter(Boolean).join(" ") || undefined;
  const presetGroupName = typeof label === "string" ? label : `${startLabel} – ${endLabel}`;

  const updateRange = (next: DateRange, nextBadStart = badStart, nextBadEnd = badEnd) => {
    onChange(next);
    onInvalid?.(nextBadStart || nextBadEnd || isReversedDateRange(next));
  };

  return (
    <fieldset className={className ? `${s.group} ${className}` : s.group} disabled={disabled}>
      <legend className={s.legend}>
        {label}
        {required !== null && <Marker required={required} />}
      </legend>
      {presets && presets.length > 0 && (
        <div role="group" aria-label={t("uiDate.presets", { label: presetGroupName })} className={s.presets}>
          {presets.map((preset) => {
            const off = disabled || rangePresetDisabled(preset, { min, max });
            const active = rangePresetMatches(value, preset.range);
            return (
              <button
                key={preset.id ?? `${preset.range.start}:${preset.range.end}`}
                type="button"
                className={s.preset}
                aria-pressed={active}
                aria-disabled={off || undefined}
                aria-describedby={off ? describedBy : undefined}
                onClick={() => {
                  if (off) return;
                  setBadStart(false);
                  setBadEnd(false);
                  updateRange(preset.range, false, false);
                }}
              >
                {preset.label}
              </button>
            );
          })}
        </div>
      )}
      <div className={s.inputs}>
        <div className={s.endpoint}>
          <label className={s.subLabel} htmlFor={startId}>{startLabel}</label>
          <DateInput
            id={startId}
            value={value.start}
            onChange={(start) => updateRange({ ...value, start })}
            onInvalid={(invalid) => {
              setBadStart(invalid);
              onInvalid?.(invalid || badEnd || reversed);
            }}
            required={required === true}
            today={today}
            min={min}
            max={max}
            disabled={disabled}
            aria-describedby={describedBy}
            aria-invalid={error != null ? true : undefined}
          />
        </div>
        <span className={s.separator} aria-hidden="true">–</span>
        <div className={s.endpoint}>
          <label className={s.subLabel} htmlFor={endId}>{endLabel}</label>
          <DateInput
            id={endId}
            value={value.end}
            onChange={(end) => updateRange({ ...value, end })}
            onInvalid={(invalid) => {
              setBadEnd(invalid);
              onInvalid?.(badStart || invalid || reversed);
            }}
            required={required === true}
            today={today}
            min={min}
            max={max}
            disabled={disabled}
            aria-describedby={describedBy}
            aria-invalid={shownError != null ? true : undefined}
          />
        </div>
      </div>
      {hint != null && <p id={hintId} className={s.hint}>{hint}</p>}
      {shownError != null && (
        <p id={errorId} role={reversed ? "alert" : undefined} className={s.error}>
          {shownError}
        </p>
      )}
    </fieldset>
  );
}

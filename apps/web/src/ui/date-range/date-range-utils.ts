// SPDX-License-Identifier: LicenseRef-Proprietary
import { inBounds, isDate } from "../date/days";

export type DateRange = {
  /** ISO date `YYYY-MM-DD`, or `""` when empty. */
  start: string;
  /** ISO date `YYYY-MM-DD`, or `""` when empty. */
  end: string;
};

export type DateRangePreset = {
  id?: string;
  label: string;
  range: DateRange;
  disabledReason?: string;
};

/** True when both dates are valid ISO dates and `end` precedes `start`. */
export function isReversedDateRange(range: DateRange): boolean {
  return isDate(range.start) && isDate(range.end) && range.end < range.start;
}

/** True when both endpoints are valid dates, `end >= start`, and both sit inside optional bounds. */
export function isValidDateRange(range: DateRange, bounds?: { min?: string; max?: string }): boolean {
  if (!isDate(range.start) || !isDate(range.end)) return false;
  if (range.end < range.start) return false;
  return inBounds(range.start, bounds?.min, bounds?.max) && inBounds(range.end, bounds?.min, bounds?.max);
}

/** True when the current range equals a preset's start and end dates. */
export function rangePresetMatches(current: DateRange, preset: DateRange): boolean {
  return current.start === preset.start && current.end === preset.end;
}

/** True when a preset is disabled by reason or falls outside the allowed bounds. */
export function rangePresetDisabled(preset: DateRangePreset, bounds?: { min?: string; max?: string }): boolean {
  if (preset.disabledReason) return true;
  return !isValidDateRange(preset.range, bounds);
}

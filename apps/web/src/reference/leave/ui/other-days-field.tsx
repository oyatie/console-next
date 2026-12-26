// SPDX-License-Identifier: LicenseRef-Proprietary
import { leavePeriodText } from "../../../lib/leave-text";
import { todayKst } from "../../../lib/pure/today";
import { failureText } from "../../../lib/refusal";
import { DateField } from "../../../ui/date/date-field";
import type { OtherDays } from "./use-other-days";

/** The first day of leave on other days. A day it could not be filed on is refused at the field. */
export function OtherDaysField({ other, label, min, optional }: { other: OtherDays; label: string; min?: string; optional?: boolean }) {
  return (
    <DateField
      label={label}
      required={optional ? false : null}
      value={other.start}
      onChange={other.setStart}
      onInvalid={other.setInvalid}
      today={todayKst()}
      min={min}
      displayFormat="short-weekday"
      // One day says itself; longer leave says where it ends.
      echo={other.days && other.days.end_date !== other.days.start_date ? leavePeriodText(other.days) : undefined}
      error={other.error ? failureText(other.error) : undefined}
    />
  );
}

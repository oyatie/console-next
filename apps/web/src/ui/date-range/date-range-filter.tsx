// SPDX-License-Identifier: LicenseRef-Proprietary
import { CalendarDays, X } from "lucide-react";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { IconButton } from "../button/button";
import { PopoverButton } from "../popover/popover-button";
import { DateRangePicker, type DateRange } from "./date-range-picker";
import s from "./date-range-filter.module.css";

/** A toolbar's date range as one control: the range in words, its two dates in a popover, and one press to clear it. */
export function DateRangeFilter({ label, startLabel, endLabel, value, onChange, max }: {
  label: string;
  startLabel: string;
  endLabel: string;
  value: DateRange;
  onChange: (range: DateRange) => void;
  max?: string;
}) {
  const on = Boolean(value.start || value.end);
  const words = on ? t("common.dateRange", { from: value.start ? fmtDate(value.start) : "", to: value.end ? fmtDate(value.end) : "" }).trim() : t("common.dateRange.all");
  return (
    <div className={s.range}>
      <PopoverButton chip label={`${label} ${words}`} title={label} trigger={<><CalendarDays size={14} aria-hidden /><bdi className="muted">{label}</bdi><bdi className="num">{words}</bdi></>}>
        {() => <DateRangePicker label={label} startLabel={startLabel} endLabel={endLabel} required={null} value={value} max={max} onChange={onChange} />}
      </PopoverButton>
      {on && <IconButton label={`${label} · ${t("asof.clearRange")}`} onClick={() => onChange({ start: "", end: "" })}><X size={14} aria-hidden /></IconButton>}
    </div>
  );
}

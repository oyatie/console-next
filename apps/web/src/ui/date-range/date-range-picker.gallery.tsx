// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { tg } from "@console/i18n/gallery";
import { DateRangePicker, type DateRange, type DateRangePreset } from "./date-range-picker";

export const order = 121;

const TODAY = "2026-10-15";
const PRESETS: readonly DateRangePreset[] = [
  { id: "oct", label: tg("date.monthEnd"), range: { start: "2026-10-01", end: "2026-10-31" } },
  { id: "q4", label: tg("date.nextMonth"), range: { start: "2026-10-01", end: "2026-12-31" } },
];

/** Date range picker with quick presets and reversed-range error state. */
export default function DateRangePickerGallery() {
  const [range, setRange] = useState<DateRange>({ start: "2026-10-01", end: "2026-10-31" });
  const [invalidRange, setInvalidRange] = useState<DateRange>({ start: "2026-10-20", end: "2026-10-10" });

  return (
    <section className="card gallery__section">
      <h2 className="toolbar__title">{tg("field.avgPeriod")}</h2>
      <div className="grid-3">
        <DateRangePicker
          label={tg("field.avgPeriod")}
          startLabel={t("benefits.effective")}
          endLabel={t("benefits.retires")}
          required
          today={TODAY}
          value={range}
          onChange={setRange}
          presets={PRESETS}
          hint={tg("date.basis")}
        />
        <DateRangePicker
          label={tg("field.avgPeriod")}
          startLabel={t("benefits.effective")}
          endLabel={t("benefits.retires")}
          required={false}
          today={TODAY}
          value={invalidRange}
          onChange={setInvalidRange}
        />
      </div>
    </section>
  );
}

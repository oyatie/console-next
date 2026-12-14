// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { Field } from "../field/field";
import { TimeField } from "./time-field";

export const order = 122;

/** 24-hour HH:MM time inputs with range bounds and invalid state. */
export default function TimeFieldGallery() {
  const [start, setStart] = useState("09:00");
  const [end, setEnd] = useState("18:00");
  const [late, setLate] = useState("22:30");

  return (
    <section className="card gallery__section">
      <h2 className="toolbar__title">{t("uiShiftBar.table")}</h2>
      <div className="grid-3">
        <Field label={t("attendance.sub.fromTime")} required>
          {(p) => <TimeField {...p} value={start} onChange={(next) => setStart(next)} step={15} />}
        </Field>
        <Field label={t("attendance.sub.toTime")} required>
          {(p) => <TimeField {...p} value={end} onChange={(next) => setEnd(next)} min={start} allow24 step={15} />}
        </Field>
        <Field label={t("attendance.sub.toTime")} required error={t("uiField.rangeOverflow")}>
          {(p) => <TimeField {...p} value={late} onChange={(next) => setLate(next)} max="21:00" />}
        </Field>
      </div>
    </section>
  );
}

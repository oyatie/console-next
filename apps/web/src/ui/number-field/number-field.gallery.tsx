// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { tg } from "@console/i18n/gallery";
import { Field } from "../field/field";
import { MoneyField, NumberField } from "./number-field";

export const order = 96;

/** Integer, decimal, ungrouped port, and KRW money inputs. */
export default function NumberFieldGallery() {
  const [pay, setPay] = useState("2750000");
  const [hours, setHours] = useState("2.5");
  const [port, setPort] = useState("993");
  const [weight, setWeight] = useState("40");

  return (
    <section className="card gallery__section">
      <h2 className="toolbar__title">{tg("field.pay")}</h2>
      <div className="grid-3">
        <Field label={tg("field.pay")} required hint={tg("field.payHint")}>
          {(p) => <MoneyField {...p} value={pay} onChange={setPay} />}
        </Field>
        <Field label={t("attendance.issues.otHours")} required>
          {(p) => <NumberField {...p} variant="decimal" min={0.5} step={0.5} value={hours} onChange={setHours} />}
        </Field>
        <Field label={t("mailSettings.port")} required>
          {(p) => <NumberField {...p} variant="integer" useGrouping={false} min={1} max={65535} value={port} onChange={setPort} />}
        </Field>
        <Field label={t("evaluation.weight")} required>
          {(p) => <NumberField {...p} variant="integer" min={0} max={100} unit="%" value={weight} onChange={setWeight} />}
        </Field>
        <Field label={tg("field.pay")} required error={tg("field.payLow")}>
          {(p) => <MoneyField {...p} value="2000000" onChange={() => undefined} />}
        </Field>
      </div>
    </section>
  );
}

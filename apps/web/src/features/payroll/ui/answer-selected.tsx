// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { Button, Check } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { Field, TextInput } from "../../../ui/field/field";
import s from "./payroll-console.module.css";

/** One answer for the page's questions about days without a record. The reason stays for the next page. */
export function AnswerSelected({ open, selected, changed, onSelect, pending, onAnswer }: {
  open: readonly string[];
  selected: readonly string[];
  /** The people whose question changed after it was ticked. */
  changed: readonly string[];
  onSelect: (ids: readonly string[]) => void;
  pending: boolean;
  onAnswer: (action: "CONFIRM" | "HOLD", reason?: string) => void;
}) {
  const [reason, setReason] = useState("");
  const count = selected.length;
  const label = t("payrollRun.exceptions.selectUnrecorded", { count: open.length });
  return (
    <Card label={label}>
      <div className={s.sectionStack}>
        <Check checked={count === open.length} onChange={on => onSelect(on ? open : [])}>{label}</Check>
        {changed.length > 0 && <div role="status">{t("payrollRun.exceptions.changedSelected", { names: changed.join(", ") })}</div>}
        {/* Drawn before anybody is ticked, or the questions under this card would move away from the next press. */}
        <Field label={t("payrollRun.exceptions.reason")} required={null}>
          {props => <TextInput {...props} value={reason} onChange={event => setReason(event.target.value)} />}
        </Field>
        <div className={s.headActions}>
          <Button size="sm" variant="primary" disabled={pending || !count} onClick={() => onAnswer("CONFIRM", reason.trim() || undefined)}>{t("payrollRun.exceptions.confirmSelected", { count })}</Button>
          <Button size="sm" disabled={pending || !count || !reason.trim()} onClick={() => onAnswer("HOLD", reason.trim())}>{t("payrollRun.exceptions.holdSelected", { count })}</Button>
        </div>
      </div>
    </Card>
  );
}

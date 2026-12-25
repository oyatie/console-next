// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { Button, Check } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { Field, TextInput } from "../../../ui/field/field";
import s from "./payroll-console.module.css";

/** One reason and one press for several of the page's open questions. The reason stays for the next page. */
export function AnswerSelected({ open, selected, onSelect, pending, onAnswer }: {
  open: readonly string[];
  selected: readonly string[];
  onSelect: (ids: readonly string[]) => void;
  pending: boolean;
  onAnswer: (action: "CONFIRM" | "HOLD", reason: string) => void;
}) {
  const [reason, setReason] = useState("");
  const count = selected.length;
  const answer = (action: "CONFIRM" | "HOLD") => ({ disabled: pending || !reason.trim(), onClick: () => onAnswer(action, reason.trim()) });
  return (
    <Card label={t("payrollRun.exceptions.selectAll", { count: open.length })}>
      <div className={s.sectionStack}>
        <Check checked={count === open.length} onChange={on => onSelect(on ? open : [])}>{t("payrollRun.exceptions.selectAll", { count: open.length })}</Check>
        {count > 0 && (
          <>
            <Field label={t("payrollRun.exceptions.reason")} required>
              {props => <TextInput {...props} value={reason} onChange={event => setReason(event.target.value)} />}
            </Field>
            <div className={s.headActions}>
              <Button size="sm" variant="primary" {...answer("CONFIRM")}>{t("payrollRun.exceptions.confirmSelected", { count })}</Button>
              <Button size="sm" {...answer("HOLD")}>{t("payrollRun.exceptions.holdSelected", { count })}</Button>
            </div>
          </>
        )}
      </div>
    </Card>
  );
}

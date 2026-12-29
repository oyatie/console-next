// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState, type ReactNode } from "react";
import { t } from "@console/i18n";
import { Button, Check } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { Field, TextInput } from "../../../ui/field/field";
import { UninsuredAnswer } from "./uninsured-answer";
import s from "./payroll-console.module.css";

/** One answer for the page's questions of one kind. The reason stays for the next page. */
export function AnswerSelected({ label, uninsured, own, keep = 0, onKeep, open, selected, changed, apart = [], holdEffect, onSelect, pending, onAnswer }: {
  label: string;
  /** Why no pension is taken is one of a list. */
  uninsured?: boolean;
  /** The answers of a question that is not confirmed or held back. */
  own?: ReactNode;
  /** How many are answered as the year before, and the press that does it. */
  keep?: number;
  onKeep?: () => void;
  open: readonly string[];
  selected: readonly string[];
  /** The people whose question changed after it was ticked. */
  changed: readonly string[];
  /** The people whose question of this kind needs an answer of its own. */
  apart?: readonly string[];
  /** What a hold does to this pay. */
  holdEffect?: ReactNode;
  onSelect: (ids: readonly string[]) => void;
  pending: boolean;
  onAnswer: (action: "CONFIRM" | "HOLD", reason?: string) => void;
}) {
  const [reason, setReason] = useState("");
  const count = selected.length;
  return (
    <Card label={label}>
      <div className={s.sectionStack}>
        <Check checked={count === open.length} onChange={on => onSelect(on ? open : [])}>{label}</Check>
        {changed.length > 0 && <div role="status">{t("payrollRun.exceptions.changedSelected", { names: changed.join(", ") })}</div>}
        {apart.length > 0 && <div>{t("payrollRun.exceptions.apart", { names: apart.join(", ") })}</div>}
        {/* Drawn before anybody is ticked, or the questions under this card would move away from the next press. */}
        {own ? <div className={s.headActions}>{own}</div> : uninsured ? (
          <div className={s.headActions}>
            {onKeep && keep > 0 && !count
              ? <Button size="sm" variant="primary" disabled={pending} onClick={onKeep}>{t("payrollRun.exceptions.keepReasons", { count: keep })}</Button>
              : <UninsuredAnswer count={count} blocked={pending || !count} onAnswer={why => onAnswer("CONFIRM", why)} />}
          </div>
        ) : (
          <>
            <Field label={t("payrollRun.exceptions.reason")} required={null}>
              {props => <TextInput {...props} value={reason} onChange={event => setReason(event.target.value)} />}
            </Field>
            {holdEffect}
            <div className={s.headActions}>
              <Button size="sm" variant="primary" disabled={pending || !count} onClick={() => onAnswer("CONFIRM", reason.trim() || undefined)}>{t("payrollRun.exceptions.confirmSelected", { count })}</Button>
              <Button size="sm" disabled={pending || !count || !reason.trim()} onClick={() => onAnswer("HOLD", reason.trim())}>{t("payrollRun.exceptions.holdSelected", { count })}</Button>
            </div>
          </>
        )}
      </div>
    </Card>
  );
}

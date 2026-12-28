// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button-base";
import { SelectField } from "../../../ui/select/select-field";
import { PENSION_REASONS } from "../domain/run-lifecycle";
import { pensionReason } from "../domain/pension-reason";

/** The answer to a pension base of 0: why nothing is taken for the pension. */
export function UninsuredAnswer({ count, last, onPick, blocked, onAnswer }: {
  /** How many people it answers for, where they were picked. */
  count?: number;
  /** The reason of the year before. */
  last?: string | null;
  onPick?: (reason: string | null) => void;
  blocked: boolean;
  onAnswer: (reason: string) => void;
}) {
  const [reason, setReason] = useState(pensionReason(last) ? last! : null);
  return (
    <>
      <SelectField label={t("payrollRun.exceptions.pensionReason")} hideLabel placeholder={t("payrollRun.exceptions.pensionReason")}
        options={PENSION_REASONS.map((id) => ({ id, label: pensionReason(id)! }))} value={reason} onChange={(next) => (setReason(next), onPick?.(next))} />
      <Button size="sm" variant="primary" disabled={blocked || !reason} onClick={() => reason && onAnswer(reason)}>
        {count ? t("payrollRun.exceptions.confirmSelected", { count }) : t("payrollRun.exceptions.confirm")}
      </Button>
    </>
  );
}

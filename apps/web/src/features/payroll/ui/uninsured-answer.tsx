// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button-base";
import { SelectField } from "../../../ui/select/select-field";
import { PENSION_REASONS } from "../domain/run-lifecycle";

/** The answer to a pension base of 0: why nothing is taken for the pension. */
export function UninsuredAnswer({ blocked, onAnswer }: { blocked: boolean; onAnswer: (reason: string) => void }) {
  const [reason, setReason] = useState<string | null>(null);
  return (
    <>
      <SelectField label={t("payrollRun.exceptions.pensionReason")} hideLabel placeholder={t("payrollRun.exceptions.pensionReason")}
        options={PENSION_REASONS.map((id) => ({ id, label: t(`payrollRun.exceptions.pensionReason.${id}`) }))} value={reason} onChange={setReason} />
      <Button size="sm" variant="primary" disabled={blocked || !reason} onClick={() => reason && onAnswer(reason)}>
        {t("payrollRun.exceptions.confirm")}
      </Button>
    </>
  );
}

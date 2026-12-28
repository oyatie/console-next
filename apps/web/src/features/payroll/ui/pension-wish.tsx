// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Check } from "../../../ui/button/button";
import { recordFirstMonthPension } from "../api";
import { payrollLifecycleError } from "../present";

/** Whether somebody pays the pension of the month they start in: ticking it calculates the run with it. */
export function FirstMonthPension({ run, employee, wished }: { run: string; employee: string; wished: boolean }) {
  const ask = useCommand({
    run: (next: boolean, key: string) => recordFirstMonthPension(run, { employee_id: employee, wished: next }, key),
    invalidates: ["/api/v1/payroll"],
    awaitFirstRead: true,
    announce: () => t("payrollRun.calculate.done"),
  });
  return (
    <>
      <Check switch checked={ask.isSending ? !wished : wished} disabled={ask.isPending} onChange={ask.mutate}>{t("payrollRun.pension.firstMonth")}</Check>
      <CommandError error={ask.error} own={payrollLifecycleError} />
    </>
  );
}

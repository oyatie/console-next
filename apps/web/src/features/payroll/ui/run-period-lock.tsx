// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { LOCK_READS, lockPeriod } from "../../../reference/periods/api";
import { Button } from "../../../ui/button/button-base";
import { commitLabel } from "../../../ui/composer/actions";
import type { PayrollRunDetail } from "../domain/run-register";

/**
 * Locks the run's own pay period from its close check: the lock that check asks for (payroll, the run's pay group, its
 * dates) for the monthly payroll close, in one press. The period lock page stays for any other period or reason.
 */
export function LockRunPeriod({ run }: { run: PayrollRunDetail["run"] }) {
  const lock = useCommand({
    run: (_: void, key: string) =>
      lockPeriod({ domain: "payroll", payGroupId: run.pay_group_id ?? undefined, periodStart: run.period_start, periodEnd: run.period_end, reasonCode: "MONTHLY_PAYROLL_CLOSE" }, key),
    invalidates: [...LOCK_READS, "/api/v1/payroll"],
    awaitFirstRead: true,
    announce: () => t("payrollRun.lock.done"),
  });
  return (
    <>
      <Button size="sm" pending={lock.isPending} onClick={() => lock.mutate(undefined)}>{commitLabel({ kind: "periodLock", mode: "apply" })}</Button>
      <CommandError error={lock.error} />
    </>
  );
}

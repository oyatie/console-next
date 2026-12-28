// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button, Check } from "../../../ui/button/button";
import { recordPensionWish } from "../api";
import { payrollLifecycleError } from "../present";

/** Notes whether these people pay a pension they do not owe, and calculates the run once with it. */
const useWish = (run: string, employees: readonly string[]) => useCommand({
  run: (wished: boolean, key: string) => recordPensionWish(run, { employee_ids: [...employees], wished }, key),
  invalidates: ["/api/v1/payroll"],
  awaitFirstRead: true,
  announce: () => t("payrollRun.calculate.done"),
});

/** After 60 the service bills only whoever applied to it themself. */
const PensionApplied = () => <div className="muted">{t("payrollRun.pension.applied")}</div>;

/** The wish of one person on their pay: the pension of the month they start in, or going on after 60. */
export function PensionWish({ run, employee, after60, wished }: { run: string; employee: string; after60: boolean; wished: boolean }) {
  const wish = useWish(run, [employee]);
  return (
    <>
      <Check switch checked={wish.isSending ? !wished : wished} disabled={wish.isPending} onChange={wish.mutate}>{t(after60 ? "payrollRun.pension.after60" : "payrollRun.pension.firstMonth")}</Check>
      {after60 ? <PensionApplied /> : wished && <span className="muted">{t("payrollRun.pension.report")}</span>}
      <CommandError error={wish.error} own={payrollLifecycleError} />
    </>
  );
}

/**
 * Whether somebody over 60 goes on, for one person with what it costs or for several. `listed`: the answer for several
 * stands above and says what it depends on. For several it is drawn before anybody is ticked: the questions under it
 * would move away from the next press.
 */
export function PensionQuestion({ run, employees, won, listed, blocked }: { run: string; employees: readonly string[]; won?: number; listed?: boolean; blocked: boolean }) {
  const wish = useWish(run, employees);
  const count = employees.length, off = blocked || wish.isPending || !count;
  return (
    <>
      {!listed && <PensionApplied />}
      <Button size="sm" disabled={off} onClick={() => wish.mutate(true)}>
        {won == null ? t("payrollRun.pension.continueSelected", { count }) : t("payrollRun.pension.continue", { amount: fmtNumber(won) })}
      </Button>
      <Button size="sm" disabled={off} onClick={() => wish.mutate(false)}>
        {won == null ? t("payrollRun.pension.stopSelected", { count }) : t("payrollRun.pension.stop")}
      </Button>
      <CommandError error={wish.error} own={payrollLifecycleError} />
    </>
  );
}

// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { CommandError } from "../../../lib/react/command-error";
import { Receipt } from "../../../ui/receipt/receipt";
import type { useClock } from "./use-clock";

/** What the last clock-in or clock-out came to: its receipt, or why it was refused. */
export function ClockOutcome({ clock }: { clock: ReturnType<typeof useClock> }) {
  return (
    <>
      {clock.receipt ? <Receipt state="recorded" message={clock.receipt} /> : null}
      <CommandError
        error={clock.error}
        own={code => (code === "attendance.refuse.missing_grant" || code === "attendance.refuse.console_clock_out_disabled" ? t(code) : undefined)}
      />
    </>
  );
}

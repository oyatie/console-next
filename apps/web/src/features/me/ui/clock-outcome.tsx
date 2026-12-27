// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtDateShortWeekday } from "@console/i18n/format";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { Button } from "../../../ui/button/button";
import { RecordBannerBand } from "../../../ui/patterns/record-banner-band";
import { Receipt } from "../../../ui/receipt/receipt";
import type { useClock } from "./use-clock";

/** What the last clock-in or clock-out came to: its receipt, or why it was refused. Above it, why there is no button, and who can record what this page cannot. */
export function ClockOutcome({ clock }: { clock: ReturnType<typeof useClock> }) {
  const missed = clock.missed && t(clock.late ? "me.attendance.clock.missedLate" : "me.attendance.clock.missed", { date: fmtDateShortWeekday(clock.missed) });
  return (
    <>
      {clock.unread && <QueryState inline q={clock.unread}>{() => null}</QueryState>}
      {missed && <RecordBannerBand tone="warn"><bdi>{missed}</bdi></RecordBannerBand>}
      {clock.receipt ? <Receipt placement="docked" state="recorded" message={clock.receipt} actions={<Button variant="ghost" onClick={clock.dismiss}>{t("uiReceipt.dismiss")}</Button>} /> : null}
      <CommandError error={clock.error} />
    </>
  );
}

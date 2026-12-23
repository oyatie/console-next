// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { Clock } from "lucide-react";
import { t } from "@console/i18n";
import { fmtTimeKst } from "@console/i18n/format";
import { Button } from "../../../ui/button/button";
import { Dialog } from "../../../ui/dialog";
import { CLOCK_NOTE, type useClock } from "./use-clock";
import s from "./me.module.css";

/** The next clock record as one press. Its place is held until it is known whether there is one, so nothing beside it moves. */
export function ClockButton({ clock: { next }, size }: { clock: ReturnType<typeof useClock>; size?: "sm" }) {
  const [asked, setAsked] = useState<string>();
  if (!next) return null;
  const look = { size, variant: "primary", className: s.nowrap } as const;
  const label = <>{!size && <Clock size={14} aria-hidden="true" />}{next.label}</>;
  if (next.undecided) return <Button {...look} className={s.held}>{label}</Button>;
  if (next.barred) return <Button {...look} aria-disabled="true" aria-describedby={CLOCK_NOTE}>{label}</Button>;
  return (
    <>
      <Button {...look} pending={next.pending} onClick={() => {
        const since = next.soonAfter();
        if (since) setAsked(since);
        else next.record();
      }}>
        {label}
      </Button>
      <Dialog open={asked !== undefined} size="sm" title={t("me.attendance.clock.soon", { time: fmtTimeKst(asked) })} onClose={() => setAsked(undefined)}>
        <div className={s.sectionTools}>
          <Button variant="primary" onClick={() => { setAsked(undefined); next.record(); }}>{next.label}</Button>
          <Button onClick={() => setAsked(undefined)}>{t("composer.dismiss")}</Button>
        </div>
      </Dialog>
    </>
  );
}

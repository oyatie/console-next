// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState, type ReactNode } from "react";
import { Clock as ClockIcon } from "lucide-react";
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { Dialog } from "../../../ui/dialog";
import { CLOCK_NOTE, type useClock } from "./use-clock";
import s from "./me.module.css";

type Clock = ReturnType<typeof useClock>;

/**
 * The next clock record as one press, and beside it the clock-out of whoever is still at work long after clocking in.
 * Its place is held until it is known whether there is one, so nothing beside it moves.
 */
export function ClockButton({ clock: { next, late }, size }: { clock: Clock; size?: "sm" }) {
  if (!next) return null;
  const look = { size, variant: "primary", className: s.nowrap } as const;
  const label = <>{!size && <ClockIcon size={14} aria-hidden="true" />}{next.label}</>;
  if (next.undecided) return <Button {...look} className={s.held}>{label}</Button>;
  if (next.barred) return <Button {...look} aria-disabled="true" aria-describedby={CLOCK_NOTE}>{label}</Button>;
  return (
    <>
      {late && <Press press={late} size={size}>{late.label}</Press>}
      <Press press={next} {...look}>{label}</Press>
    </>
  );
}

/** Records at once, or after its question. */
function Press({ press, children, ...look }: { press: NonNullable<Clock["next"] | Clock["late"]>; children: ReactNode; size?: "sm"; variant?: "primary"; className?: string }) {
  const [asked, setAsked] = useState<string>();
  return (
    <>
      <Button {...look} pending={press.pending} onClick={() => {
        const question = press.question();
        if (question) setAsked(question);
        else press.record();
      }}>
        {children}
      </Button>
      <Dialog open={asked !== undefined} size="sm" title={asked ?? ""} onClose={() => setAsked(undefined)}>
        <div className={s.sectionTools}>
          <Button variant="primary" onClick={() => { setAsked(undefined); press.record(); }}>{press.label}</Button>
          <Button onClick={() => setAsked(undefined)}>{t("composer.dismiss")}</Button>
        </div>
      </Dialog>
    </>
  );
}

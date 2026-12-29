// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { Button } from "../../../ui/button/button";
import { Muted } from "../../../ui/muted/muted";
import { WholeDates } from "../../../ui/whole-dates";
import { AppliedToast, ReceiptRegion } from "../../../ui/receipt/applied-receipt";
import { EntityError } from "./entity-error";
import { rowless, type Plan, type ShownDay } from "./use-planned";
import { held, useRecordLock } from "./use-record-lock";

/** One planned day beside a fact: what it brings, and the press that takes all of that day back. */
function Line({ plan, day, given, children }: { plan: Plan; day: ShownDay; given?: boolean; children: string }) {
  const loading = useRecordLock() === "loading";
  const verb = t("entityRecord.planned.withdraw", { count: Math.max(1, day.own.length) });
  return (
    <div className="row">
      <Muted><WholeDates>{children}</WholeDates></Muted>
      {plan.offered && day.open && !given && (
        <Button variant="link" {...held(loading)} disabled={plan.busy} aria-label={t("entityRecord.planned.withdrawOf", { date: fmtDate(day.from), verb })}
          onClick={(ev) => plan.withdraw(day.from, ev.currentTarget.closest(".row")?.parentElement?.parentElement)}>
          {verb}
        </Button>
      )}
    </div>
  );
}

/** The planned values of one fact, under the one that stands. */
export function Planned({ plan, fact }: { plan: Plan | null; fact: string }) {
  return plan?.days.map((day) => {
    const f = day.facts.find((x) => x.key === fact && x.row !== false);
    return f && <Line key={day.from} plan={plan} day={day} given={f.given}>{t("entityRecord.planned.value", { date: fmtDate(day.from), value: f.value })}</Line>;
  });
}

/** What is planned and has no row on the page. */
export function PlannedRest({ plan }: { plan: Plan | null }) {
  return plan && rowless(plan).map((day) => (
    <Line key={day.from} plan={plan} day={day}>{[t("entityRecord.history.from", { date: fmtDate(day.from) }), ...day.facts.map((f) => `${f.label} ${f.value}`)].join(" · ")}</Line>
  ));
}

/** What came of the press: its receipt with the undo, or why it was refused. */
export function PlannedOutcome({ plan }: { plan: Plan }) {
  return (
    <>
      <EntityError error={plan.error} />
      {plan.done && <ReceiptRegion placement="docked"><AppliedToast message={plan.done.message} undoing={plan.undoing} onDismiss={plan.dismiss} onUndo={plan.done.undone ? undefined : plan.undo} /></ReceiptRegion>}
    </>
  );
}

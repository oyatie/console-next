// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { todayKst } from "../../../lib/pure/today";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { KeyValue } from "../../../ui/key-value/key-value";
import s from "./exit.module.css";
import { ExitPaymentStatement } from "./exit-payment-statement";
import { DateField } from "../../../ui/date/date-field";
import { inBounds, isDate } from "../../../ui/date/days";
import { caseQuery, planExitPaymentDate, problemOf } from "../api";

type Deadline = components["schemas"]["ExitSettlementDeadline"];

export function ExitPaymentPlan({ caseId, row }: { caseId: string; row: Deadline }) {
  const current = useQuery({ ...caseQuery(caseId), enabled: false });
  const [edit, setEdit] = useState<{ expected: string | null; date: string } | null>(null);
  const [invalid, setInvalid] = useState(false);
  const command = useCommand({
    run: (input: { expected: string | null; date: string }) => planExitPaymentDate(caseId, row.kind, input.date, input.expected),
    invalidates: ["/api/v1/hr/exit-cases"],
    awaitFirstRead: true,
    onSuccess: () => setEdit(null),
  });
  const maximum = [row.regular_pay_date, row.deadline_status === "RELEASED" ? row.due_date : undefined]
    .filter((d): d is string => Boolean(d)).sort()[0];
  const minimum = row.opens_on ?? undefined;
  const valid = edit && !invalid && isDate(edit.date) && inBounds(edit.date, minimum, maximum);
  return <>
    {row.planned_pay_date && <time dateTime={row.planned_pay_date}>{t("exit.paymentTiming.recorded", { date: fmtDate(row.planned_pay_date) })}</time>}
    {row.can_plan && (!edit ? <Button size="sm" variant="ghost" onClick={() => {
      command.reset();
      setInvalid(false);
      setEdit({ expected: row.planned_pay_date ?? null, date: row.planned_pay_date ?? (row.payment_timing === "REGULAR" ? row.regular_pay_date ?? "" : "") });
    }}>{t("exit.paymentTiming.choose")}</Button> : <>
      <DateField label={t("exit.paymentTiming.date")} required value={edit.date} onChange={date => setEdit({ ...edit, date })} onInvalid={setInvalid} today={todayKst()} min={minimum} max={maximum} disabled={command.isPending} />
      <CommandError error={command.error} />
      <Button size="sm" disabled={!valid || command.isPending} onClick={() => command.mutate(edit, { onError: error => {
        if (problemOf(error)?.status === 409) void current.refetch();
      } })}>{t("exit.paymentTiming.save")}</Button>
      <Button size="sm" variant="ghost" disabled={command.isPending} onClick={() => setEdit(null)}>{t("exit.paymentTiming.cancel")}</Button>
    </>)}
  </>;
}

/** The company's regular pay date and the decision required for each payable component. */
export function ExitPaymentTiming({ caseId, deadlines }: { caseId: string; deadlines: readonly Deadline[] | undefined }) {
  const items = deadlines?.flatMap(d => d.payment_timing ? [{
    key: d.kind,
    label: t(`exit.deadline.${d.kind}`),
    value: <>
      {d.regular_pay_date && <time dateTime={d.regular_pay_date}>{t("exit.paymentTiming.regularDate", {date:fmtDate(d.regular_pay_date)})}</time>}
      {(!d.planned_pay_date || d.payment_timing === "VERIFY_DEADLINE") && <>
        {d.regular_pay_date && " · "}{t(`exit.paymentTiming.${d.payment_timing}`)}
        {d.payment_timing === "OFF_CYCLE_REQUIRED" && d.due_date && <> · {t("exit.paymentTiming.latest", { date: fmtDate(d.due_date) })}</>}
      </>}
      <ExitPaymentPlan caseId={caseId} row={d} />
      <ExitPaymentStatement caseId={caseId} row={d} />
    </>,
  }] : []);
  if (!items?.length) return null;
  return <section aria-labelledby="exit-payment-timing">
    <h3 id="exit-payment-timing" className={s.groupTitle}>{t("exit.paymentTiming")}</h3>
    <KeyValue items={items} />
  </section>;
}

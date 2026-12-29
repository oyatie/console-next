// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { askedText, leavePeriodText, movedLeaveText, type LeaveQuestion } from "../../../lib/leave-text";
import { focusSoon } from "../../../lib/react/announce";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { OtherDaysField } from "../../../reference/leave/ui/other-days-field";
import { useOtherDays } from "../../../reference/leave/ui/use-other-days";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import { FormSection } from "../../../ui/patterns/form-section";
import { keepLeaveDays, moveLeaveRequest, type LeaveRequestView } from "../api";
import s from "./other-days-answer.module.css";

type Days = Parameters<typeof leavePeriodText>[0];
const CHANGED = ["/api/v2/me/leave", "/api/v1/me/action-inbox", "/api/v1/approvals", "/api/v2/leave"] as const;

/** An approver asked whether another day would do: the applicant moves the request, or keeps its `own` days. */
export function OtherDaysAnswer({ id, own, asked, onAnswered }: { id: string; own: Days; asked: LeaveQuestion; onAnswered: (said: string) => void }) {
  const kept = t("leave.otherDays.kept", { days: leavePeriodText(own) });
  const other = useOtherDays(id, asked.start_date ?? "");
  const move = useCommand({
    run: (days: NonNullable<typeof other.days>, idempotency_key) => moveLeaveRequest(id, { idempotency_key, ...days }),
    invalidates: CHANGED,
    settle: true,
    onSuccess: (_filed, days) => onAnswered(movedText(days)),
    announce: (_filed, days) => movedText(days),
  });
  const keep = useCommand({
    run: () => keepLeaveDays(id),
    invalidates: CHANGED,
    settle: true,
    onSuccess: () => onAnswered(kept),
    announce: () => kept,
  });
  const busy = move.isPending || keep.isPending;
  return (
    <div className={`form ${s.answer}`}>
      <OtherDaysField other={other} label={t("leave.otherDays.day")} />
      <CommandError error={move.error ?? keep.error} />
      <div className="form__actions">
        <Button disabled={busy} onClick={() => { move.reset(); keep.mutate(undefined); }}>{t("leave.otherDays.keep", { days: leavePeriodText(own) })}</Button>
        <Button disabled={busy || !other.days} onClick={() => { keep.reset(); if (other.days) move.mutate(other.days); }}>{t("leave.otherDays.move")}</Button>
      </div>
    </div>
  );
}

const movedText = (days: Days) => t("leave.otherDays.moved", { days: leavePeriodText(days) });

/** The person's own requests an approver asked about, above the form, and what was answered last. */
export function LeaveQuestions({ items }: { items: readonly LeaveRequestView[] }) {
  const [said, setSaid] = useState<string>();
  return (
    <>
      {said && <Banner tone="ok">{said}</Banner>}
      {items.map(item => item.status === "pending" && item.other_days && !item.other_days.kept && (
        <FormSection key={item.id}>
          <strong role="heading" aria-level={2} className="t-sm t-medium t-ink">{t("leave.otherDays.title")} · {movedLeaveText(item)}</strong>
          <bdi>{askedText(item.other_days)}</bdi>
          <OtherDaysAnswer id={item.id} own={item} asked={item.other_days} onAnswered={text => { setSaid(text); focusSoon("leave-request-title"); }} />
        </FormSection>
      ))}
    </>
  );
}

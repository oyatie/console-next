// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { leavePeriodText, movedLeaveText, type LeaveQuestion } from "../../../lib/leave-text";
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

const CHANGED = ["/api/v2/me/leave", "/api/v1/me/action-inbox", "/api/v1/approvals", "/api/v2/leave"] as const;

/** An approver asked whether another day would do: the applicant moves the request, or keeps its days. */
export function OtherDaysAnswer({ id, asked, onAnswered }: { id: string; asked: LeaveQuestion; onAnswered: (said: string) => void }) {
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
    onSuccess: () => onAnswered(t("leave.otherDays.kept")),
    announce: () => t("leave.otherDays.kept"),
  });
  const busy = move.isPending || keep.isPending;
  const by = asked.asked_by;
  const said = asked.message ? [by, asked.message].filter(Boolean).join(": ") : by && t("leave.otherDays.by", { name: by });
  return (
    <div className={`form ${s.answer}`}>
      {said && <bdi>{said}</bdi>}
      <OtherDaysField other={other} label={t("leave.otherDays.day")} />
      <CommandError error={move.error ?? keep.error} />
      <div className="form__actions">
        <Button disabled={busy} onClick={() => { move.reset(); keep.mutate(undefined); }}>{t("leave.otherDays.keep")}</Button>
        <Button disabled={busy || !other.days} onClick={() => { keep.reset(); if (other.days) move.mutate(other.days); }}>{t("leave.otherDays.move")}</Button>
      </div>
    </div>
  );
}

const movedText = (days: Parameters<typeof leavePeriodText>[0]) => t("leave.otherDays.moved", { days: leavePeriodText(days) });

/** The person's own requests an approver asked about, above the form, and what was answered last. */
export function LeaveQuestions({ items }: { items: readonly LeaveRequestView[] }) {
  const [said, setSaid] = useState<string>();
  return (
    <>
      {said && <Banner tone="ok">{said}</Banner>}
      {items.map(item => item.status === "pending" && item.other_days && !item.other_days.kept && (
        <FormSection key={item.id}>
          <strong role="heading" aria-level={2} className="t-sm t-medium t-ink">{t("leave.otherDays.title")} · {movedLeaveText(item)}</strong>
          <OtherDaysAnswer id={item.id} asked={item.other_days} onAnswered={text => { setSaid(text); focusSoon("leave-request-title"); }} />
        </FormSection>
      ))}
    </>
  );
}

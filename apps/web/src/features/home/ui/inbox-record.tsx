// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { APPROVAL_ROLE, label } from "../../../lib/labels";
import { askedText } from "../../../lib/leave-text";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { Button } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { DeadlineChip } from "../../../ui/deadline-chip/deadline-chip";
import { EmptyState } from "../../../ui/empty-state";
import { KeyValue } from "../../../ui/key-value/key-value";
import type { AttentionInboxItem } from "../domain/inbox-filter";
import { InboxActivity } from "./inbox-activity";
import { InboxComments } from "./inbox-comments";
import { Subject, reasonLines, recordAction, taskTitleKey, type RowAction } from "./grouped-queue";
import s from "./worklist-console.module.css";

/** Item facts come from the loaded queue; opening a column reads only the item's own activity. */
export function InboxRecord({ item, action, extra, focusAfter, onBack }: { item?: AttentionInboxItem; action?: RowAction; extra?: RowAction; focusAfter?: string; onBack: () => void }) {
  const commentsEnabled = useReleaseToggle("inbox-comments");
  if (!item) return <EmptyState title={t("common.read.notFound.title")} reason={t("common.read.notFound.reason")} actions={<Button onClick={onBack}>{t("home.inbox.record.back")}</Button>} />;
  const facts = [
    { key: "subject", label: t(item.kind === "leave_other_days" ? "entityRecord.corrections.requester" : "home.inbox.column.subject"), value: <Subject item={item} /> },
    // The chip names whose answer it waits for.
    ...(item.who && item.kind !== "leave_answer_waiting" ? [{ key: "owner", label: t("home.inbox.column.owner"), value: item.kind.startsWith("org_change") ? label(APPROVAL_ROLE, item.who) : item.who }] : []),
  ];
  if (item.due) facts.push({ key: "due", label: t("home.inbox.column.due"), value: <>
    {item.days_remaining != null && <DeadlineChip days={item.days_remaining} severity={item.dueTone === "danger" ? "over" : item.dueTone === "warn" ? "due" : "far"} />}
    <div className="num"><time dateTime={item.due}>{fmtDateTime(item.due)}</time></div>
  </> });
  else if (item.age_days != null) facts.push({ key: "age", label: t("home.inbox.column.due"), value: t("home.inbox.aging", { days: item.age_days }) });
  const reason = reasonLines(item).join(" · ");
  const asked = item.context?.leave?.other_days;
  if (reason) facts.push({ key: "reason", label: t("home.inbox.record.reason"), value: <>{reason}{asked && (asked.message || item.kind !== "leave_other_days") && <div><bdi>{askedText(asked)}</bdi></div>}</> });
  return <>
    <h3>{t(taskTitleKey(item))}</h3>
    <div className={s.recordFacts}>
      <div><Chip tone={item.dueTone}>{item.kind === "leave_answer_waiting" ? t("home.inbox.record.answerFrom", { name: item.who ?? "" }) : t(`home.inbox.filter.${item.lane}`)}</Chip></div>
      <KeyValue items={facts} />
      <div className="row">{action?.(item, focusAfter)}{recordAction(item, undefined, "home.inbox.record.original", focusAfter)}{extra?.(item)}</div>
    </div>
    <InboxActivity id={item.id} />
    {commentsEnabled ? <InboxComments id={item.id} /> : null}
  </>;
}

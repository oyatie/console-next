// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { INSURER, LIFECYCLE_EVENT, codeText, label } from "../../../lib/labels";
import { reasonLabel } from "../../../lib/reason-codes";
import { domainText, periodText } from "../../../reference/periods/present";
import { WorklistSubject } from "../../../ui/patterns/worklist-parts";
import type { AttentionInboxItem } from "../domain/inbox-filter";
import { hasDistinctTaskLead, shortMonthDay } from "../domain/inline-decide";
import { personOrPeople, reasonLines, taskTitleKey } from "./grouped-queue";
import s from "./worklist-console.module.css";

export function CompactSubject({ item }: { item: AttentionInboxItem }) {
  const { unlock, insurance, lifecycle, request, correction } = item.context ?? {};
  const leadShownInTask = hasDistinctTaskLead(item);
  const primary =
    item.kind === "privacy_request"
      ? (item.context?.privacy_kinds ?? [])
          .map(code => codeText(`account.privacy.kind.${code}`, t("enum.unknown")))
          .join(" · ")
      : unlock
        ? `${domainText(unlock.domain)} ${periodText(unlock)}`
        : request
          ? codeText(`requests.kind.${request.kind}`, t("requests.kind.OTHER"))
          // A title that only repeats the task names nobody.
          : leadShownInTask || item.title === t(taskTitleKey(item))
            ? ""
            : personOrPeople(item);

  const facts = item.kind === "privacy_request"
    ? [item.who, t("account.privacy.title")]
    : correction
      ? [t(`entityRecord.corrections.status.${correction.status}`), item.who]
      : unlock
        ? [
            unlock.requester,
            reasonLabel("period_unlock", unlock.reason_code, unlock.reason_entry ?? undefined),
          ]
        : insurance
          ? [
              label(INSURER, insurance.insurer),
              codeText(`statutory.${insurance.kind}`, t("home.inbox.unknown")),
              fmtDate(insurance.effective_date),
            ]
          : lifecycle
            ? [label(LIFECYCLE_EVENT, lifecycle.action_kind), fmtDate(lifecycle.effective_date)]
            : [];

  const drafterName = item.context?.drafter?.trim();
  const drafterIncluded = Boolean(drafterName && item.site?.includes(drafterName));
  const detail = [
    ...facts,
    drafterName && !drafterIncluded ? t("home.decide.drafter", { name: drafterName }) : undefined,
    item.site,
    item.ref && item.ref !== primary && !item.site ? item.ref : undefined,
  ]
    .filter(Boolean)
    .join(" · ");

  const resolvedDetail = detail || (!primary ? item.who?.trim() || item.title?.trim() || "" : "");
  const dueMd = shortMonthDay(item.due);
  const fullTitle = [primary, resolvedDetail].filter(Boolean).join(" · ");
  // Leave is due on its first day, which the line of its days says.
  const phoneDue = dueMd && !item.context?.leave && !fullTitle.includes(dueMd) ? dueMd : undefined;
  if (!primary && !resolvedDetail) return null;

  return (
    <>
      <WorklistSubject title={fullTitle}>
        {primary ? (
          <>
            <bdi className={`${s.subjectPrimary} t-ink t-medium`}>{primary}</bdi>
            {resolvedDetail ? <bdi className={`${s.subjectMeta} t-faint t-xs`}>{resolvedDetail}</bdi> : null}
          </>
        ) : (
          <bdi className={s.subjectPrimary}>{resolvedDetail}</bdi>
        )}
        {phoneDue ? <bdi className={s.phoneDue}> · {phoneDue}</bdi> : null}
      </WorklistSubject>
      {/* A phone has no reason column: what kept a change from applying is why it is here, and its days tell one leave request from the next. */}
      {(item.context?.refused || item.context?.leave) && <bdi className={s.phoneWhy}>{reasonLines(item).join(" · ")}</bdi>}
    </>
  );
}

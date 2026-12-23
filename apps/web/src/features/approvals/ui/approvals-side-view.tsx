// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { ChangeRows } from "../../../ui/change-rows/change-rows";
import { Chip } from "../../../ui/chip";
import { KeyValue } from "../../../ui/key-value/key-value";
import { PaneHead } from "../../../ui/pane-grid/pane-grid";
import { docLinkClass } from "../../../ui/patterns/document-decision-link";
import { DocLinkContent, DocLinkList } from "../../../ui/patterns/document-decision-parts";
import {
  WorklistChain,
  WorklistPadded,
  WorklistSection,
  WorklistSummaryHead,
  type WorklistChainStep,
} from "../../../ui/patterns/worklist-parts";
import type { ApprovalDocument } from "../api";
import { approvalRouteSteps, proposalDiffs, relatedApprovalLinks } from "../present";
import { ApprovalFactsContent } from "./approval-viewer";
import { LeaveDays, LeaveOthers } from "./leave-document";
import s from "./approvals-page.module.css";

export function ConsoleApprovalSideView({ document: d }: { document: ApprovalDocument }) {
  // Delegate marks ship with the return, bulk and print release, as in the list.
  const proposed = useReleaseToggle("approvals-return-bulk-print");
  const diffs = proposalDiffs(d);
  const proposalNames = Object.values(d.proposal_names ?? {}).filter(Boolean);
  const hasSummary = Boolean(d.summary && d.summary !== d.title);
  const bodyItems = d.body.filter(item => {
    if (item.key.startsWith("proposal-")) return false;
    if (hasSummary && item.value === d.summary) return false;
    if (diffs.length > 0 && proposalNames.some(name => item.label.includes(name) || item.value.includes(name))) {
      return false;
    }
    return true;
  });
  const detailItems = [
    ...(hasSummary ? [{ key: "reason", label: t("home.inbox.record.reason"), value: d.summary! }] : []),
    ...bodyItems,
  ];
  const routeSteps = approvalRouteSteps(d);
  const chainSteps: WorklistChainStep[] = d.route.map((step, index) => ({
    key: step.id,
    // A step nobody is named for shows its role as the actor, once.
    role: step.assignee ? `${index + 1} ${step.label}` : `${index + 1}`,
    actor: [
      step.assignee || step.label,
      proposed && step.acted_as_delegate_for?.name ? t("approvals.delegate.for", { name: step.acted_as_delegate_for.name }) : null,
    ]
      .filter(Boolean)
      .join(" · "),
    meta: routeSteps[index]?.meta ?? "",
    state: step.state,
  }));
  const relatedLinks = relatedApprovalLinks(d);
  return (
    <div className={s.consoleBody}>
      <WorklistSummaryHead
        kicker={
          <div className={s.consoleKicker}>
            <bdi>{d.source.label}</bdi>
            <Chip tone={d.status.tone}>{d.status.label}</Chip>
            {proposed && d.delegated_from ? (
              <Chip tone="info">{t("approvals.delegate.for", { name: d.delegated_from.name })}</Chip>
            ) : null}
          </div>
        }
        title={d.title}
      />
      <WorklistSection padded>
        <ApprovalFactsContent document={d} dense includeDocNo={false} columns={2} />
      </WorklistSection>
      {d.leave && (
        <WorklistSection>
          <PaneHead title={t("approvals.leave.days")} level={3} />
          <LeaveDays leave={d.leave} />
        </WorklistSection>
      )}
      {d.leave?.others?.length ? (
        <WorklistSection>
          <PaneHead title={t("approvals.leave.others")} level={3} />
          <LeaveOthers leave={d.leave} />
        </WorklistSection>
      ) : null}
      {diffs.length > 0 && (
        <WorklistSection>
          <PaneHead title={t("approvals.field.proposal")} level={3} />
          <ChangeRows items={diffs} />
        </WorklistSection>
      )}
      {chainSteps.length > 0 && (
        <WorklistSection>
          <PaneHead title={t("approvals.preview.route")} level={3} />
          <WorklistChain label={t("approvals.preview.route")} steps={chainSteps} />
        </WorklistSection>
      )}
      {detailItems.length > 0 ? (
        <WorklistSection>
          <PaneHead title={t("approvals.viewer.body")} level={3} />
          <WorklistPadded>
            <KeyValue density="dense" readOnly items={detailItems} />
          </WorklistPadded>
        </WorklistSection>
      ) : null}
      {relatedLinks.length > 0 ? (
        <WorklistSection>
          <PaneHead title={t("approvals.related.title")} meta={t("approvals.related.meta")} level={3} />
          <DocLinkList columns={2}>
            {relatedLinks.map(link => (
              <Link
                key={link.key}
                to={link.to as never}
                params={("params" in link ? link.params : undefined) as never}
                search={("search" in link ? link.search : undefined) as never}
                target="_blank"
                rel="noopener noreferrer"
                className={docLinkClass}
              >
                <DocLinkContent kind={link.kind} label={link.label} />
              </Link>
            ))}
          </DocLinkList>
        </WorklistSection>
      ) : null}
    </div>
  );
}

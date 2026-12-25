// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { APPROVAL_ROLE, label } from "../../../lib/labels";
import { freshOnOpen } from "../../../lib/query";
import { focusSoon } from "../../../lib/react/announce";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { ORG_READS } from "../../../reference/org/api";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { commitLabel } from "../../../ui/composer/actions";
import { DecisionPane } from "../../../ui/decision-pane/decision-pane";
import { changeCommands, changeQuery } from "../api";
import { noteApproved } from "./use-note";
import { mustOpen, useShownChange } from "./use-shown-change";
import s from "./org-change-worklist.module.css";

/** Shared compact reject/approve button pair for inline worklist rows. */
export function InlineApprovalButtons({
  disabled,
  pending,
  error,
  onReject,
  onApprove,
  instead,
}: {
  disabled: boolean;
  pending: boolean;
  error: unknown;
  onReject: () => void;
  onApprove: () => void;
  /** The way on where this row may not approve. */
  instead?: ReactNode;
}) {
  return (
    <div className={s.rowActions}>
      <Button size="sm" disabled={disabled} onClick={onReject}>
        {t("uiWorklist.reject")}
      </Button>
      {instead ?? <Button variant="primary" size="sm" pending={pending} disabled={disabled} onClick={onApprove}>
        {commitLabel({ kind: "entityRecord", mode: "approve" })}
      </Button>}
      <CommandError error={error} />
    </div>
  );
}

const OpenChange = ({ id, unread }: { id: string; unread: unknown }) => <>
  <CommandError error={unread} read />
  <Link to="/org/changes/$id" params={{ id }} className={buttonClass("secondary", { size: "sm" })}>{t("home.decide.review")}</Link>
</>;

/** Inline Console row actions (reject opens the decision pane; approve decides the pending step directly). */
export function OrgChangeInlineRowActions({
  id,
  focusAfter = "inbox-title",
  onSelectForReject,
  onDecided,
}: {
  id: string;
  focusAfter?: string;
  onSelectForReject: () => void;
  onDecided?: () => void;
}) {
  const detail = freshOnOpen(useQuery({ ...changeQuery(id), refetchOnMount: "always" }));
  const step = detail.data?.approvalSteps.find(st => st.decision === "PENDING");
  const role = step ? label(APPROVAL_ROLE, step.roleKey) : "";
  const shown = useShownChange(detail.data);
  const approve = useCommand({
    run: () => changeCommands(id).decide(step!.id, "APPROVED", shown.version),
    invalidates: ["/api/v1/me/action-inbox", ...ORG_READS],
    awaitFirstRead: true,
    onSuccess: (now) => {
      noteApproved(detail.data!, now);
      if (onDecided) onDecided();
      else focusSoon(focusAfter);
    },
    announce: () => t("org.change.decided.APPROVED", { role }),
  });
  const disabled = !detail.isSuccess || detail.isPending || detail.isFetching || shown.reading || approve.isPending || !step;
  return (
    <InlineApprovalButtons
      disabled={disabled}
      pending={approve.isPending}
      error={approve.error}
      onReject={onSelectForReject}
      onApprove={() => approve.mutate(undefined)}
      instead={mustOpen(shown, approve.error) ? <OpenChange id={id} unread={shown.unread} /> : undefined}
    />
  );
}

/** Pinned side-pane decision footer for an organization-change approval item. */
export function OrgChangeWorklistDecisionFooter({
  id,
  canDecide = true,
  cannotReason,
  focusAfter = "inbox-title",
  onDecided,
}: {
  id: string;
  canDecide?: boolean;
  cannotReason?: string | null;
  focusAfter?: string;
  onDecided?: () => void;
}) {
  const [opinion, setOpinion] = useState("");
  const detail = freshOnOpen(useQuery({ ...changeQuery(id), refetchOnMount: "always" }));
  const step = detail.data?.approvalSteps.find(st => st.decision === "PENDING");
  const role = step ? label(APPROVAL_ROLE, step.roleKey) : "";
  const shown = useShownChange(detail.data);

  const decide = useCommand({
    run: (decision: "APPROVED" | "REJECTED") =>
      changeCommands(id).decide(step!.id, decision, shown.version, opinion.trim() || undefined),
    invalidates: ["/api/v1/me/action-inbox", ...ORG_READS],
    awaitFirstRead: true,
    onSuccess: (now) => {
      noteApproved(detail.data!, now);
      setOpinion("");
      if (onDecided) onDecided();
      else focusSoon(focusAfter);
    },
    announce: (_out, decision) =>
      t(decision === "APPROVED" ? "orgChange.decided.APPROVED" : "orgChange.decided.REJECTED", {
        role,
        code: detail.data?.code ?? id,
      }),
  });

  if (canDecide === false) {
    return (
      <div className="muted t-sm">
        {cannotReason ?? t("org.change.approvals.drafterCannot")}
      </div>
    );
  }

  if (detail.isError || detail.isPending || !step || shown.reading) {
    return null;
  }
  if (shown.unread) return <div className={s.footerWrap}><OpenChange id={id} unread={shown.unread} /></div>;

  return (
    <div className={s.footerWrap}>
      <CommandError error={decide.error} />
      <DecisionPane
        resetKey={id}
        held={!shown.settled}
        opinion={opinion}
        onOpinionChange={setOpinion}
        pending={decide.isPending ? (decide.variables === "REJECTED" ? "reject" : "approve") : undefined}
        onApprove={() => decide.mutate("APPROVED")}
        onReject={() => decide.mutate("REJECTED")}
      />
    </div>
  );
}

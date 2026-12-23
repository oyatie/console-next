// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { isMessageId, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { reasonCodesQuery, reasonOptions, type ReasonDomain } from "../../../lib/reason-codes";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { announce } from "../../../lib/react/announce";
import { readsAreStale } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { ApprovalCard } from "../../../ui/approval-card/approval-card";
import { buttonClass } from "../../../ui/button/button-class";
import { Card } from "../../../ui/card/card";
import { commitLabel } from "../../../ui/composer/actions";
import { Field } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { PaneHead } from "../../../ui/pane-grid/pane-grid";
import { docLinkClass } from "../../../ui/patterns/document-decision-link";
import { DocDecisionPad, DocLinkContent, DocLinkList } from "../../../ui/patterns/document-decision-parts";
import { ReasonField } from "../../../ui/reason/reason-field";
import { reasonProblem, type Reason } from "../../../ui/reason/reason";
import type { ApprovalDecision, ApprovalDocument } from "../api";
import { decisionRefusalText, relatedApprovalLinks } from "../present";
import { BalanceImportLink } from "./leave-document";
import { SoleHolderApproval } from "./sole-holder-approval";
import { useApprovalDecisionCommand, useDecisionOffered } from "./use-approval-decision";

const emptyReason = (): Reason => ({ code: null, memo: "" });
/** The longest note a reason takes (the reason catalog's own limit). */
const NOTE_MAX = 1000;
/** How long a request that opened by itself is on screen before its buttons take a pointer. */
const POINTER_WAITS_MS = 1500;
type DecisionForm = "reject" | "return";
const PENDING = { APPROVE: "approve", REJECT: "reject", RETURN: "return", TIME_CHANGE: "timeChange" } as const;

/** The words for a consequence key; a key this build does not know stays visible as itself. */
const consequenceText = (key: string) => {
  const id = `approvals.consequence.${key}`;
  return isMessageId(id) ? t(id) : key;
};

/**
 * A line that replaces the card takes the focus the card held, which the browser has left on the page by then. Focus
 * the person put elsewhere stays, and the line is said through the shell's live region instead: a status drawn with
 * its words already in it is not read out by every screen reader. Defined once, so React calls it when the line is
 * drawn and not on every render; a line that already has focus, as on the second call StrictMode makes, is not said.
 */
const takeDroppedFocus = (line: HTMLElement | null) => {
  if (!line) return;
  if (document.activeElement === document.body) line.focus();
  else if (document.activeElement !== line) announce(line.textContent);
};

/** The reasons of one decision, from the catalog domain the server names. */
function useDecisionReasons(domain: string | undefined) {
  const known = domain as ReasonDomain | undefined;
  const q = useQuery({ ...reasonCodesQuery(known ?? "org_change_reject"), enabled: Boolean(known) });
  const options = known ? reasonOptions(known, q.data?.items) : [];
  // The catalog marks which code needs a written note; the field takes one such code.
  return { codes: options.map(o => ({ code: o.value, label: o.label })), other: options.find(o => o.requiresNote)?.value ?? "OTHER" };
}

export function ApprovalDecisionPanel({
  document: d,
  receipt: controlledReceipt,
  onReceipt,
  onDecisionStart,
  showNext = false,
  docked = false,
  compact = false,
  showRelated = false,
  controller,
  after,
}: {
  document: ApprovalDocument;
  receipt?: string;
  /** `status` is the source's status key after the decision; a sole holder can only approve. */
  onReceipt?: (text: string, status: string) => void;
  onDecisionStart?: () => void;
  showNext?: boolean;
  docked?: boolean;
  compact?: boolean;
  showRelated?: boolean;
  controller?: ReturnType<typeof useApprovalDecisionCommand>;
  /** What was decided just before, said above this decision, and whether this request then opened by itself. */
  after?: { said: string; openedByItself: boolean };
}) {
  // Its buttons then came to stand under a resting pointer, where a second press meant for the decision before would
  // count: the pointer waits. The keyboard does not, as its focus went to the row and comes here only on purpose.
  const [pointerWaits, setPointerWaits] = useState(Boolean(after?.openedByItself));
  useEffect(() => {
    const timer = setTimeout(() => setPointerWaits(false), POINTER_WAITS_MS);
    return () => clearTimeout(timer);
  }, []);
  const [opinion, setOpinion] = useState("");
  const [reasons, setReasons] = useState<Record<DecisionForm, Reason>>({ reject: emptyReason(), return: emptyReason() });
  const offered = useDecisionOffered(d);
  const internal = useApprovalDecisionCommand(d.id, onReceipt);
  const { command, localReceipt } = controller ?? internal;
  // A solo approval's receipt stays where its card was once the next read offers nothing.
  const [soloReceipt, setSoloReceipt] = useState<string>();
  const receipt = controlledReceipt ?? localReceipt ?? soloReceipt;
  const actions = d.my_actions;
  // Leave a person has is not refused: approve, or ask for another time. One that cannot be approved is sent back.
  const timeChange = actions.kind === "approve" ? actions.time_change : undefined;
  const allowReturnBulkPrint = useReleaseToggle("approvals-return-bulk-print");
  const returnAction = allowReturnBulkPrint && actions.kind === "approve" ? actions.return : undefined;
  const sendBack = timeChange ? actions.send_back : undefined;
  const requiresStepUp = Boolean(d.step_up_required || (actions.kind === "approve" && actions.step_up_required));
  const catalog = {
    reject: useDecisionReasons(actions.reject?.reason_domain),
    return: useDecisionReasons(returnAction?.reason_domain),
  };
  const submit = (decision: ApprovalDecision["decision"]) => {
    onDecisionStart?.();
    const decisionForm = decision === "REJECT" ? "reject" : decision === "RETURN" ? "return" : undefined;
    const reason = decisionForm ? reasons[decisionForm] : undefined;
    command.mutate({
      decision,
      seen_fingerprint: d.fingerprint,
      // On leave the text is a message to the applicant; one left unsent does not go out with an approval.
      opinion: d.leave && decision === "APPROVE" ? "" : opinion.trim(),
      stepUpRequired: decision === "APPROVE" && requiresStepUp,
      ...(reason?.code ? { reason_code: reason.code, ...(reason.memo.trim() ? { note: reason.memo.trim() } : {}) } : {}),
    });
  };
  const cancelled = command.error instanceof Error && command.error.message === "passkey_cancelled";
  const visibleError = cancelled ? null : command.error;
  const ownError = (code: string) =>
    code === "approval_document_changed"
      ? t("approvals.viewer.changed")
      : code === "passkey_step_up_failed"
        ? t("approvals.viewer.stepUpFailed")
        : code === "passkey_step_up_required"
          ? t("approvals.viewer.stepUpRequired")
          : code === "approval_head_unresolved"
            ? t("approvals.viewer.headUnresolved")
            : code === "approval_delegation_sod_violation"
              ? t("approvals.viewer.delegationSod")
              : code === "approval_decision_unavailable" || code === "leave_period_closed" || code === "leave_no_scheduled_workdays"
                ? decisionRefusalText(code)
                : undefined;
  // Only the action the server offers is drawn; nothing is inferred from the document's status.
  const reject = actions.kind === "approve" ? actions.reject : undefined;
  const decidable = reject ?? timeChange;
  if (actions.kind === "approve" && actions.sole_holder && !receipt) {
    return <>
      {after && <div>{after.said}</div>}
      <SoleHolderApproval d={d} offer={actions.sole_holder} onReceipt={text => { setSoloReceipt(text); onReceipt?.(text, "APPROVED"); }} />
    </>;
  }
  // A card drawn here that a later read no longer offers means someone else has decided: the status line says so, in
  // place of the card. A decision of this person's on its way is still pending here, and shows nothing of the kind.
  const withdrawn = offered && !decidable && !receipt && !command.isPending && !visibleError;
  const status = receipt ?? (withdrawn ? t("approvals.viewer.unavailable") : undefined);
  const statusLine = status && <p role="status" tabIndex={withdrawn ? -1 : undefined} ref={withdrawn ? takeDroppedFocus : undefined}>{status}</p>;
  if (!decidable && !receipt && !command.isPending) {
    const content = visibleError ? <CommandError error={visibleError} own={ownError} /> : statusLine;
    if (!content) return null;
    return docked ? <DocDecisionPad>{content}</DocDecisionPad> : <Card title={t("approvals.viewer.decision")}>{content}</Card>;
  }
  const stale = readsAreStale(visibleError) && command.variables?.seen_fingerprint === d.fingerprint;
  const currentStepIdx = d.route.findIndex(step => step.state === "current");
  const currentStep = currentStepIdx >= 0 ? d.route[currentStepIdx] : undefined;
  const stepMeta = currentStep
    ? [
        `${currentStepIdx + 1} ${currentStep.label}`,
        currentStep.assignee,
        d.revision > 1 ? t("approvals.viewer.revision", { revision: d.revision }) : null,
      ]
        .filter(Boolean)
        .join(" · ")
    : d.revision > 1
      ? t("approvals.viewer.revision", { revision: d.revision })
      : undefined;
  const dueDate = d.due_at ? fmtDate(d.due_at.slice(0, 10)) : d.facts.find(fact => fact.key === "due")?.value;
  const relatedLinks = docked && showRelated ? relatedApprovalLinks(d) : [];
  const opinionField = (label: string, required: boolean) => (
    <Field label={label} required={required} hint={required || docked ? undefined : t("approvals.viewer.opinionHint")}>
      {props => <TextArea {...props} rows={compact && !required ? 1 : undefined} maxLength={d.opinion_max} value={opinion} onChange={event => setOpinion(event.target.value)} />}
    </Field>
  );

  return (
    <>
      <ApprovalCard
        docked={docked}
        compact={compact}
        progress={after?.said}
        pointerWaits={pointerWaits}
        eyebrow={[d.source.label, d.document_no].filter(Boolean).join(" · ")}
        step={!compact && currentStep ? t("orgChange.turn", { role: currentStep.label }) : undefined}
        due={!compact && docked && dueDate ? t("approvals.console.due", { date: dueDate }) : undefined}
        title={docked ? t("approvals.console.myDecision") : t("approvals.viewer.decision")}
        // What approving does is not said of leave that cannot be approved.
        consequence={d.leave && d.decision_refusal ? "" : timeChange?.available ? t("approvals.leave.nobodyOnDuty") : consequenceText(d.consequence)}
        approveLabel={commitLabel({ kind: "entityRecord", mode: "approve" })}
        {...(d.leave && !sendBack?.reject
          ? { rejectLabel: undefined, rejectConsequence: undefined, onReject: undefined }
          : {
              rejectLabel: t("uiApprovalCard.reject"),
              rejectConsequence: sendBack ? t("approvals.leave.rejectThen") : reject ? consequenceText(reject.consequence) : "",
              onReject: () => submit("REJECT"),
            })}
        {...(sendBack || (reject && returnAction)
          ? {
              returnLabel: t("uiApprovalCard.return"),
              returnConsequence: sendBack ? t("approvals.leave.timeChangeThen") : consequenceText(returnAction!.consequence),
              onReturn: () => submit("RETURN"),
            }
          : { returnLabel: undefined, returnConsequence: undefined, onReturn: undefined })}
        timeChange={timeChange?.available ? {
          trigger: t("approvals.leave.timeChange"),
          label: t("approvals.leave.timeChangeSend"),
          consequence: t("approvals.leave.timeChangeThen"),
          onSend: () => submit("TIME_CHANGE"),
        } : undefined}
        reason={form =>
          timeChange || form === "timeChange" ? opinionField(t("approvals.leave.timeChangeMessage"), form === "timeChange") : reject && (form === "reject" || returnAction) ? (
            <ReasonField
              label={t("approvals.viewer.reason")}
              codes={catalog[form].codes}
              other={catalog[form].other}
              value={reasons[form]}
              onChange={reason => setReasons(current => ({ ...current, [form]: reason }))}
              memoMax={NOTE_MAX}
            />
          ) : null
        }
        reasonMissing={timeChange ? t("approvals.leave.timeChangeMissing") : undefined}
        reasonComplete={form => timeChange || form === "timeChange" ? form !== "timeChange" || opinion.trim() !== "" : Boolean(reject) && catalog[form].codes.length > 0 && reasonProblem(reasons[form], catalog[form].other) === null}
        onApprove={() => submit("APPROVE")}
        pending={command.isPending ? PENDING[command.variables?.decision ?? "APPROVE"] : undefined}
        approveBlocked={stale ? t("approvals.viewer.changed") : timeChange && d.decision_refusal ? <>{decisionRefusalText(d.decision_refusal)}{d.decision_refusal === "leave_balance_unknown" && <BalanceImportLink />}</> : undefined}
        staleBlocked={stale ? t("approvals.viewer.changed") : undefined}
        meta={docked ? stepMeta : t("approvals.viewer.revision", { revision: d.revision })}
        receipt={statusLine}
        next={
          receipt && showNext ? (
            <Link to="/approvals" search={{}} className={buttonClass("secondary", { size: "sm" })}>
              {t("approvals.title")}
            </Link>
          ) : undefined
        }
      >
        <CommandError error={visibleError} own={ownError} />
        {d.leave ? null : opinionField(t("approvals.viewer.opinion"), false)}
      </ApprovalCard>
      {relatedLinks.length > 0 ? (
        <>
          <PaneHead title={t("approvals.related.title")} meta={t("approvals.related.meta")} level={3} />
          <DocLinkList>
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
        </>
      ) : null}
    </>
  );
}

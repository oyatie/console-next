// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { approvedNote } from "../../../reference/org/domain/found";
import { decideApproval, type ApprovalDecision, type ApprovalDocument } from "../api";

type Receipt = Awaited<ReturnType<typeof decideApproval>>;

/** What was recorded; `tone` when something still stands in the way of it. */
export type DecisionReceipt = ReturnType<typeof approvedNote>;

/** What was recorded, from the decision and the document's status after it, and what an approved change meets on its day. */
const receiptOf = (r: Receipt): DecisionReceipt =>
  r.effective_date ? approvedNote({}, recorded(r).replace(/\.$/, ""), { status: r.status, effectiveDate: r.effective_date, preflight: r.preflight }) : { message: recorded(r) };
const recorded = (r: Receipt) =>
  r.decision === "REJECTED"
    ? t("approvals.receipt.rejected")
    : r.decision === "RETURNED"
      ? t("approvals.receipt.returned")
      : r.decision === "APPROVED"
        ? t(r.status === "IN_APPROVAL" ? "approvals.receipt.approvedNext" : "approvals.receipt.approvedFinal")
        : t("approvals.receipt.recorded");

type ApprovalDecisionInput = ApprovalDecision & { stepUpRequired?: boolean };

export function useApprovalDecisionCommand(documentId: string, onReceipt?: (receipt: DecisionReceipt) => void) {
  const [localReceipt, setLocalReceipt] = useState<DecisionReceipt>();
  const command = useCommand({
    run: (input: ApprovalDecisionInput, key: string) => {
      const { stepUpRequired, ...body } = input;
      return decideApproval(documentId, body, key, { stepUpRequired });
    },
    invalidates: ["/api/v1/approvals"],
    settle: true,
    onSuccess: result => {
      const receipt = receiptOf(result);
      setLocalReceipt(receipt);
      onReceipt?.(receipt);
    },
    announce: r => receiptOf(r).message,
  });
  return { command, localReceipt };
}

/**
 * Whether the server offers a decision on `d`, or did on an earlier read while `d` has stayed the document shown;
 * showing no document or another one ends that. Hosts keep the panel, and the panel keeps the card's place, that
 * long, so a later read that withdraws the decision can be said where the card was.
 */
export function useDecisionOffered(d: ApprovalDocument | undefined) {
  const [heldId, setHeldId] = useState<string>();
  const id = d?.my_actions.kind === "approve" && (d.my_actions.reject || d.my_actions.sole_holder) ? d.id : heldId === d?.id ? heldId : undefined;
  if (id !== heldId) setHeldId(id);
  return id !== undefined;
}

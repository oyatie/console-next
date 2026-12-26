// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Banner } from "../../../ui/banner/banner";
import { Button, Check } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { OverrideSheet } from "../../../ui/override-sheet/override-sheet";
import { decideAsSoleHolder, type ApprovalDocument, type SoleHolderOffer } from "../api";
import { DECISION_READS } from "./use-approval-decision";

/**
 * The server offers the only holder of a decision approval on a recorded exception: an acknowledgement and a passkey
 * bound to the offer. The browser never infers that nobody else could decide.
 */
export function SoleHolderApproval({ d, offer, onReceipt }: { d: ApprovalDocument; offer: SoleHolderOffer; onReceipt?: (text: string) => void }) {
  const [open, setOpen] = useState(false);
  // The acknowledgement holds for the offer it was given on: an offer refreshed after a refusal asks again.
  const [acknowledgedFor, setAcknowledgedFor] = useState<string>();
  const acknowledged = acknowledgedFor === offer.payload_hash;
  const run = useCommand({
    run: (_: void, key: string) => decideAsSoleHolder(d, offer, key),
    invalidates: [...DECISION_READS, "/api/v1/payroll"],
    settle: true,
    onSuccess: () => { setOpen(false); onReceipt?.(t("approvals.sole.recorded")); },
    announce: () => t("approvals.sole.recorded"),
  });
  const cancelled = run.error instanceof Error && run.error.message === "passkey_cancelled";
  // With nobody else to read it, the notice is the approver's own copy, and the words say so.
  const at = fmtDate(offer.review_due_at);
  const review = offer.self_receipt ? t("approvals.sole.reviewSelf", { at }) : t("approvals.sole.review", { count: offer.notice_count, at });
  const acknowledge = offer.self_receipt ? t("approvals.sole.acknowledgeSelf") : t("approvals.sole.acknowledge", { count: offer.notice_count });
  return <Card title={t("approvals.viewer.decision")}>
    <Button variant="primary" onClick={() => { setAcknowledgedFor(undefined); setOpen(true); }}>{t("approvals.sole.open")}</Button>
    <OverrideSheet open={open} title={t("approvals.sole.open")} risk="high"
      rule={{ title: t("approvals.sole.rule"), detail: review }}
      route={{ kind: "sole-holder", binding: { action: "EXCEPTION_DECIDE", hash: offer.payload_hash.slice(0, 12) }, notified: offer.notice_count }}
      reason={<>
        <Check checked={acknowledged} onChange={on => setAcknowledgedFor(on ? offer.payload_hash : undefined)}>{acknowledge}</Check>
        {cancelled ? <Banner tone="info" live="polite">{t("orgChange.sole.cancelled")}</Banner>
          : <CommandError focusOnRefusal error={run.error} own={code => code === "step_up_failed" ? t("orgChange.sole.stepUpFailed")
            : code === "approval_document_changed" ? t("orgChange.sole.offerChanged")
            : code === "acknowledge_sole_holder" ? t("orgChange.sole.acknowledgeRequired") : undefined} />}
      </>}
      reasonComplete={acknowledged} reasonMissing={t("orgChange.sole.acknowledgeMissing")} commitLabel={t("approvals.sole.approve")} pending={run.isPending} error={run.error}
      onCommit={() => run.mutate(undefined)} onClose={() => setOpen(false)} />
  </Card>;
}

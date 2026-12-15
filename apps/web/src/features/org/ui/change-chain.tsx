import type { components } from "@console/api/schema";
import { isMessageId, t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { APPROVAL_ROLE, STEP_DECISION, label } from "../../../lib/labels";
import { ChainStepper, type ChainStep } from "../../../ui/chain-stepper/chain-stepper";

type Detail = components["schemas"]["OrgChangeDetail"];

/**
 * The approval chain by role, with the decider's name once decided. Steps the change never reached after a
 * rejection or a cancellation read "not reached", not "waiting" (D5). Named approvers wait on BW-01.
 */
export function ChangeChain({ d, flat = false }: { d: Detail; flat?: boolean }) {
  const decided = d.approvalSteps.filter((s) => s.decision === "APPROVED").length;
  const ended = d.status === "REJECTED" || d.status === "CANCELLED";
  const current = d.status === "IN_APPROVAL" ? d.approvalSteps.find((s) => s.decision === "PENDING")?.id : undefined;
  const steps: ChainStep[] = d.approvalSteps.map((s) => {
    const role = label(APPROVAL_ROLE, s.roleKey);
    if (s.decision !== "PENDING") {
      const msgKey = `orgChange.chain.${s.decision}`;
      const decidedLabel = isMessageId(msgKey) ? t(msgKey, { at: fmtDateTime(s.decidedAt) }) : `${label(STEP_DECISION, s.decision)} · ${fmtDateTime(s.decidedAt)}`;
      return {
        key: s.id,
        who: s.decidedByName ? t("orgChange.chain.decidedBy", { role, name: s.decidedByName }) : role,
        state: s.decision === "APPROVED" ? "done" : "failed",
        meta: <>{decidedLabel}{s.memo && <> · {s.memo}</>}</>,
      };
    }
    if (s.id === current) return { key: s.id, who: role, state: "current", meta: t("orgChange.chain.current"), note: t("orgChange.turn.who") };
    return { key: s.id, who: role, state: "waiting", meta: ended ? t("orgChange.chain.skipped") : undefined };
  });
  const body = <ChainStepper steps={steps} label={t("orgChange.chain.title", { n: decided, total: d.approvalSteps.length })} />;
  if (flat) return body;
  return (
    <section className="card panel" aria-labelledby="approvals">
      <h2 id="approvals" className="panel__title" tabIndex={-1}>{t("orgChange.chain.title", { n: decided, total: d.approvalSteps.length })}</h2>
      {body}
    </section>
  );
}

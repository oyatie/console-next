import type { ReactNode } from "react";
import type { components } from "@console/api/schema";
import { isMessageId, t } from "@console/i18n";
import { fmtDate, fmtDateTime } from "@console/i18n/format";
import { APPROVAL_ROLE, STEP_DECISION, label } from "../../../lib/labels";
import { ChainStepper, type ChainStep } from "../../../ui/chain-stepper/chain-stepper";

type Detail = components["schemas"]["OrgChangeDetail"];

/**
 * The approval chain: each step's role with the person who decided it, else the one it is assigned to, and until when.
 * Steps the change never reached after a rejection or a cancellation read "not reached", not "waiting" (D5). Every step
 * keeps the same two lines, so a decision does not move the record under it; why it was rejected is said beside it.
 */
export function ChangeChain({ d }: { d: Detail }) {
  const decided = d.approvalSteps.filter((s) => s.decision === "APPROVED").length;
  const ended = d.status === "REJECTED" || d.status === "CANCELLED";
  const current = d.status === "IN_APPROVAL" ? d.approvalSteps.find((s) => s.decision === "PENDING")?.id : undefined;
  const steps: ChainStep[] = d.approvalSteps.map((s) => {
    const role = label(APPROVAL_ROLE, s.roleKey);
    const name = s.decision === "PENDING" ? s.assignedUserName : s.decidedByName;
    const step = (state: ChainStep["state"], line: ReactNode): ChainStep => ({ key: s.id, state, who: <><strong>{name ? t("orgChange.chain.decidedBy", { role, name }) : role}</strong><br />{line}</> });
    if (s.decision !== "PENDING") {
      const msgKey = `orgChange.chain.${s.decision}`;
      const decidedLabel = isMessageId(msgKey) ? t(msgKey, { at: fmtDateTime(s.decidedAt) }) : `${label(STEP_DECISION, s.decision)} · ${fmtDateTime(s.decidedAt)}`;
      return s.decision === "APPROVED" ? step("done", <>{decidedLabel}{s.memo && <> · {s.memo}</>}</>) : step("failed", decidedLabel);
    }
    if (s.id !== current) return step("waiting", t(ended ? "orgChange.chain.skipped" : "orgChange.chain.waiting"));
    return step("current", <>{t("orgChange.chain.current")}{s.dueAt && <> · {t("orgChange.until", { date: fmtDate(s.dueAt) })}</>}</>);
  });
  return <ChainStepper steps={steps} label={t("orgChange.chain.title", { n: decided, total: d.approvalSteps.length })} />;
}

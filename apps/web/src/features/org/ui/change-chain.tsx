import type { ReactNode } from "react";
import type { components } from "@console/api/schema";
import { isMessageId, t } from "@console/i18n";
import { fmtDate, fmtDayClock } from "@console/i18n/format";
import { ORG_CHANGE_STATUS, STEP_DECISION, actor, label, labeled } from "../../../lib/labels";
import { ChainStepper, type ChainStep } from "../../../ui/chain-stepper/chain-stepper";
import { stepName, stepWho, type PlannedStep } from "../present";

type Detail = components["schemas"]["OrgChangeDetail"];
const lines = (key: string, state: ChainStep["state"], who: string, line: ReactNode): ChainStep => ({ key, state, who: <><strong>{who}</strong><br />{line}</> });
const until = (at: string) => t("orgChange.until", { date: fmtDate(at) });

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
    const who = stepWho(s, s.decision === "PENDING" ? stepName(s) : s.decidedByName);
    const step = (state: ChainStep["state"], line: ReactNode) => lines(s.id, state, who, line);
    if (s.decision !== "PENDING") {
      const msgKey = `orgChange.chain.${s.decision}`;
      const decidedLabel = isMessageId(msgKey) ? t(msgKey, { at: fmtDayClock(s.decidedAt) }) : `${label(STEP_DECISION, s.decision)} · ${fmtDayClock(s.decidedAt)}`;
      return s.decision === "APPROVED" ? step("done", <>{decidedLabel}{s.memo && <> · {s.memo}</>}</>) : step("failed", decidedLabel);
    }
    if (s.id !== current) return step("waiting", t(ended ? "orgChange.chain.skipped" : "orgChange.chain.waiting"));
    return step("current", <>{t("orgChange.chain.current")}{s.dueAt && <> · {until(s.dueAt)}</>}</>);
  });
  return <ChainStepper steps={steps} label={t("orgChange.chain.title", { n: decided, total: d.approvalSteps.length })} />;
}

/** Who would decide a draft submitted now, in order, drawn as the chain it becomes. */
export function PlannedChain({ d, steps }: { d: Detail; steps: PlannedStep[] }) {
  return <ChainStepper label={t("orgChange.chain.planned")} steps={[
    lines("draft", "current", t("orgChange.chain.decidedBy", { role: t("approvals.field.requester"), name: actor(d.draftedByName) }), labeled(ORG_CHANGE_STATUS, d.status).label),
    ...steps.map((s, i) => lines(`${s.stepOrder}`, "waiting", stepWho(s, s.assignedUserName), i === 0 ? until(s.dueAt) : t("orgChange.chain.waiting"))),
  ]} />;
}

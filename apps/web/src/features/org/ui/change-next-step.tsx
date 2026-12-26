import { useState, type ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import type { OrgChangeDetail } from "@console/api/pending";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { focusSoon } from "../../../lib/react/announce";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { failureText } from "../../../lib/refusal";
import { APPROVAL_ROLE, actor, label } from "../../../lib/labels";
import { todayKst } from "../../../lib/pure/today";
import { ORG_READS } from "../../../reference/org/api";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Checks } from "../../../ui/choice/checks";
import { Composer } from "../../../ui/composer/composer";
import { blockerCodes, changeCommands, movedElsewhere, probed, refusalOf } from "../api";
import { findingText } from "../../../reference/org/domain/found";
import { stepName, stepWho, submittedText, submitWords, type Names, type NextStep, type PlannedStep } from "../present";
import { CancelDialog } from "./cancel-dialog";
import { ChangeApply } from "./change-apply";
import { ChangeDecision } from "./change-decision";
import { ChangeWarnings } from "./change-preflight";
import { ChangeRedraft } from "./change-redraft";
import { SoleHolderDecisionCard, SoleHolderReview } from "./sole-holder-decision";
import { elsewhereNote, type Note } from "./use-note";
import { useOrgRouted } from "./use-org-routed";
import css from "./org-change.module.css";

type Detail = OrgChangeDetail;
type Report = components["schemas"]["OrgChangePreflightReport"];
type Refetch = () => Promise<{ data?: Detail }>;

/** The next-step card: the one thing this change asks of this viewer now, with what it does said above the button. */
export function ChangeNextStep(p: {
  d: Detail;
  s: NextStep;
  title: string;
  n: Names;
  today: string;
  report?: Report;
  /** The check runs: a submit now would send the answer before it. */
  checking?: boolean;
  /** Who decides first once this draft is submitted. */
  first?: PlannedStep;
  hold: boolean;
  editor: ReactNode;
  refetch: Refetch;
  onNote: (n: Note) => void;
  onReopen: () => void;
  onEdit: () => void;
  onPreflight: () => void;
  flat?: boolean;
}) {
  const { d, s, title } = p;
  const lapsed = d.status === "IN_APPROVAL" && d.effectiveDate < p.today && <Banner tone="warn">{t("orgChange.lapsed", { date: fmtDate(d.effectiveDate) })}</Banner>;
  const memo = "step" in s ? s.step?.memo : undefined;
  // The decision is its own card (the shared approval card), not a card inside this one.
  const withdraw = (s.kind === "awaitDecision" || s.kind === "decide") && s.withdraw
    ? <Withdraw d={d} title={title} refetch={p.refetch} onNote={p.onNote} /> : null;
  const openApproval = s.kind === "awaitDecision" && <Link to="/approvals/$approvalId" params={{ approvalId: `org_change:${d.id}` }} className={buttonClass("primary")}>{t("orgChange.openApproval")}</Link>;
  const warned = <ChangeWarnings found={d.preflight?.warnings} />;
  if (d.status === "IN_APPROVAL" && d.sole_holder_decision && !p.hold)
    return <div className={css.next}>{lapsed}{warned}<SoleHolderDecisionCard key={d.sole_holder_decision.step_id} d={d} offer={d.sole_holder_decision} n={p.n} onNote={p.onNote} onReopen={p.onReopen} />{withdraw && <div className={css.bar}>{withdraw}</div>}</div>;
  if (s.kind === "decide" && !p.hold) return <div className={css.next}>{lapsed}{warned}<ChangeDecision key={s.step.id} d={d} s={s} today={p.today} refetch={p.refetch} onNote={p.onNote} onReopen={p.onReopen} />{withdraw && <div className={css.bar}>{withdraw}</div>}</div>;
  const content = (
    <div className={css.next}>
      {d.sole_holder_exception && <SoleHolderReview exception={d.sole_holder_exception} />}
      {lapsed}
      {s.kind === "submit" && <Submit d={d} title={title} report={p.report} checking={p.checking} first={p.first} refetch={p.refetch} onNote={p.onNote} onEdit={p.onEdit} onPreflight={p.onPreflight} />}
      {s.kind === "submit" && p.editor}
      {(s.kind === "draftReadOnly" || s.kind === "returnedReadOnly") && (
        <p>{t(s.kind === "returnedReadOnly" ? "orgChange.next.returned.readOnly" : "orgChange.next.draft.readOnly")}</p>
      )}
      {(s.kind === "awaitDecision" || s.kind === "decide") && (
        <>
          <p>{t("orgChange.turn", { role: stepWho(s.step, stepName(s.step)) })}</p>
          {!s.step.assignedUserName && <p className="muted">{t(s.kind === "awaitDecision" && s.drafter ? "orgChange.turn.drafter" : "orgChange.turn.who")}</p>}
          <div className={css.bar}>{openApproval}{withdraw}</div>
        </>
      )}
      {(s.kind === "scheduled" || s.kind === "awaitApply" || s.kind === "settle") && (
        <ChangeApply d={d} s={s} title={title} n={p.n} refetch={p.refetch} onNote={p.onNote} />
      )}
      {(s.kind === "redraft" || s.kind === "rejected") && s.step && (
        <>
          <p>{t("orgChange.rejected.by", { name: actor(s.step.decidedByName), role: label(APPROVAL_ROLE, s.step.roleKey) })}</p>
          {memo && <blockquote className={css.quote}>{t("orgChange.rejected.memo", { memo })}</blockquote>}
        </>
      )}
      {s.kind === "redraft" && <Redraft d={d} title={title} memo={memo} />}
      {s.kind === "applied" && <p>{t("orgChange.applied", { date: fmtDate(d.effectiveDate) })}</p>}
      {s.kind === "archived" && <p>{t("orgChange.archived", { date: fmtDate(d.updatedAt) })}</p>}
      {s.kind === "cancelled" && <Cancelled d={d} />}
    </div>
  );
  if (p.flat) return content;
  return (
    <section className="card panel" aria-labelledby="next-step">
      <h2 id="next-step" className="panel__title" tabIndex={-1}>{t("orgChange.next.title")}</h2>
      {content}
    </section>
  );
}

function Redraft({ d, title, memo }: { d: Detail; title: string; memo?: string }) {
  const [open, setOpen] = useState(false);
  // Back to the card's heading; the Console pane draws none, so back to the button that opened the form.
  if (open) return <ChangeRedraft d={d} title={title} memo={memo} onClose={() => { setOpen(false); focusSoon("next-step", "redraft-open"); }} />;
  return (
    <>
      <div className={css.bar}>
        <Button id="redraft-open" variant="primary" aria-describedby="redraft-consequence-open" onClick={() => { setOpen(true); focusSoon("redraft"); }}>{t("orgChange.redraft")}</Button>
      </div>
    </>
  );
}

/** Withdrawing a change in approval: its drafter, or whoever administers org changes. */
function Withdraw({ d, title, refetch, onNote }: { d: Detail; title: string; refetch: Refetch; onNote: (n: Note) => void }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button variant="ghost-danger" onClick={() => setOpen(true)}>{t("orgChange.withdraw")}</Button>
      <CancelDialog d={d} title={title} scheduled={false} open={open} onClose={() => setOpen(false)} refetch={refetch} onNote={onNote} />
    </>
  );
}

function Cancelled({ d }: { d: Detail }) {
  const e = [...d.events].reverse().find((x) => x.action === "cancel");
  return (
    <>
      <p>{t(e?.fromStatus === "IN_APPROVAL" ? "orgChange.withdrawnBy" : "orgChange.cancelledBy", { name: actor(e?.actorName) })}</p>
      {e?.reason && <blockquote className={css.quote}>{e.reason}</blockquote>}
    </>
  );
}

/** Submit straight from the record: the live preflight is on the page, so no dialog re-runs it. */
const SUBMITTED: Detail["status"][] = ["IN_APPROVAL", "APPROVED", "APPLIED", "SETTLING"];

function Submit({ d, title, report, checking, first, refetch, onNote, onEdit, onPreflight }: {
  d: Detail;
  title: string;
  report?: Report;
  checking?: boolean;
  first?: PlannedStep;
  refetch: Refetch;
  onNote: (n: Note) => void;
  onEdit: () => void;
  onPreflight: () => void;
}) {
  const routed = useOrgRouted();
  const [cancelling, setCancelling] = useState(false);
  // Ticks, and being asked for them, belong to the check they were made on: another answer starts without them.
  const [tried, setTried] = useState<string>();
  const [ticked, setTicked] = useState<{ on?: string; codes: string[] }>({ codes: [] });
  const receipt = report?.receipt;
  const acknowledged = ticked.on === receipt ? ticked.codes : [];
  const asks = report?.warnings.filter((x) => x.acknowledge) ?? [];
  const unread = asks.some((x) => !acknowledged.includes(x.code));
  const submit = useCommand({
    run: () =>
      // Submitted: in approval, or (decisions #26, no approval) approved for its effective date, applied, or settling a dissolve.
      probed(() => changeCommands(d.id).submit({ receipt: receipt ?? "", acknowledged }), refetch, (x) => SUBMITTED.includes(x.status), (x) => movedElsewhere(x, SUBMITTED)).then(
        (other) => ({ stopped: undefined, other }),
        (e: unknown) => {
          const refusal = refusalOf(e);
          if (refusal !== "preflight_blocked" && refusal !== "unread") throw e;
          onPreflight();
          return { stopped: refusal === "unread" ? failureText(e) : t("orgChange.unsent", { count: Math.max(1, blockerCodes(e).length) }), other: undefined };
        },
      ),
    invalidates: ORG_READS,
    onSuccess: ({ stopped, other }) =>
      onNote(other ? elsewhereNote(other)
        : stopped ? { tone: "danger", message: stopped }
        : { message: submittedText(d, title, routed, todayKst(), first) }),
  });
  const blockers = report?.blockers.length ?? 0;
  const { consequence } = submitWords(d, routed, todayKst());
  return (
    <>
      <Composer layout="inline" headingLevel={3} title="" pending={submit.isPending} loading={checking}
        action={{ kind: "orgChange", mode: routed ? "request" : d.effectiveDate > todayKst() ? "schedule" : "apply" }}
        consequence={consequence}
        sections={{ approvals: first && t("orgChange.submit.next", { role: stepWho(first, first.assignedUserName) }) }}
        error={submit.error} notice={<CommandError focusOnRefusal error={submit.error} />}
        blocked={blockers > 0 ? { reason: t("orgChange.submit.blocked", { count: blockers }), press: () => focusSoon("preflight") } : undefined}
        onSubmit={() => {
          setTried(receipt);
          if (unread) return false;
          submit.mutate(undefined);
        }}
        secondary={<><Button onClick={onEdit}>{t("orgChange.edit")}</Button><Button variant="ghost-danger" onClick={() => setCancelling(true)}>{t("orgChange.cancel")}</Button></>}
      >
        {asks.length > 0 && (
          <Checks label={t("orgChange.submit.knowing")} items={asks.map((x) => ({ id: x.code, label: findingText(x) }))} value={acknowledged}
            onChange={(codes) => setTicked({ on: receipt, codes })} error={tried === receipt && unread ? t("composer.signoffs.missing") : undefined} />
        )}
      </Composer>
      <CancelDialog d={d} title={title} scheduled={false} open={cancelling} onClose={() => setCancelling(false)} refetch={refetch} onNote={onNote} />
    </>
  );
}

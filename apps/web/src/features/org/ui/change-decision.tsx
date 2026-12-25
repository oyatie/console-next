import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
// eslint-disable-next-line no-restricted-imports -- Publish the server-confirmed decision with its receipt.
import { useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDate, fmtDateTime } from "@console/i18n/format";
import { focusSoon } from "../../../lib/react/announce";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { useDirtyEscape } from "../../../lib/react/dirty-escape";
import { landed, LANDED } from "../../../lib/react/landed";
import { useSettled } from "../../../lib/react/settled";
import { APPROVAL_ROLE, actor, label } from "../../../lib/labels";
import { ORG_READS } from "../../../reference/org/api";
import { Composer } from "../../../ui/composer/composer";
import { commitLabel } from "../../../ui/composer/actions";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import { Field } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { ApiError } from "../../../reference/authz/api";
import { accessMovesQuery, changeCommands, changeQuery, changesByStatusQuery, me, refusalOf } from "../api";
import { approvedNote } from "../../../reference/org/domain/found";
import type { NextStep } from "../present";
import type { Note } from "./use-note";
import css from "./org-change.module.css";

type Detail = components["schemas"]["OrgChangeDetail"];
type Decide = Extract<NextStep, { kind: "decide" }>;
type Refetch = () => Promise<{ data?: Detail }>;

/**
 * The decision on the step this person holds, below the record's summary. Approve and reject stand side by side; reject needs a
 * reason. There is no request-changes yet (BW-02), so the card draws none. Key it by the step id: after a
 * decision only the receipt shows, and the next step's card opens only on request, so a second click can
 * never land on the next step (role keys are not checked yet, BW-01).
 */
export function ChangeDecision({ d, s, today, refetch, onNote, onReopen }: {
  d: Detail;
  s: Decide;
  today: string;
  refetch: Refetch;
  onNote: (note: Note) => void;
  onReopen: () => void;
}) {
  const [reason, setReason] = useState("");
  const [comment, setComment] = useState("");
  // Esc closes the reject form, twice once a reason is typed.
  const [rejecting, setRejecting] = useState(false);
  const role = label(APPROVAL_ROLE, s.step.roleKey);
  const self = me();
  const qc = useQueryClient();
  // What becomes of the access is read apart from the change: the decision names the version of what is drawn.
  const closes = d.proposal.some((op) => op.op === "DISSOLVE_ORG_UNIT");
  const access = useQuery({ ...accessMovesQuery(d.id), enabled: closes });
  const version = access.data?.version ?? d.version;
  const settled = useSettled(version);
  const decide = useCommand({
    run: async (decision: "APPROVED" | "REJECTED") => {
      const memo = (decision === "REJECTED" ? reason : comment).trim() || undefined;
      try {
        const detail = await landed(() => changeCommands(d.id).decide(s.step.id, decision, version, memo), refetch, (x) => {
          // Landed only as this decision: the same person may have decided the step otherwise in another tab.
          const st = x.approvalSteps.find((y) => y.id === s.step.id);
          return st?.decidedBy === self && st?.decision === decision;
        });
        if (detail === LANDED) await refetch();
        return { decision, detail: detail === LANDED ? undefined : detail };
      } catch (e) {
        // Someone else decided this step first: say who and when, never a generic error.
        const now = refusalOf(e) === "conflict" ? (await refetch()).data?.approvalSteps.find((st) => st.id === s.step.id) : undefined;
        if (now && now.decision !== "PENDING") return { decision, elsewhere: now };
        throw e;
      }
    },
    invalidates: ORG_READS,
    onSuccess: ({ decision, detail, elsewhere }) => {
      if (elsewhere)
        return onNote({ message: t("live.notice.done_elsewhere", { actor: actor(elsewhere.decidedByName), time: fmtDateTime(elsewhere.decidedAt) }) });
      // Publish the confirmed record with its receipt; a slow re-read must not prepend history later.
      if (detail) qc.setQueryData(changeQuery(d.id).queryKey, detail);
      const next = decision === "APPROVED" ? s.next : undefined;
      onNote({
        ...approvedNote(d, t(`orgChange.decided.${decision}`, { role, code: d.code }), detail),
        hold: true,
        actions: next ? (
          <Button onClick={onReopen}>{t("orgChange.decided.openNextStep", { role: label(APPROVAL_ROLE, next.roleKey) })}</Button>
        ) : (
          <NextApproval exclude={d.id} />
        ),
      });
    },
  });
  const { ref, armed } = useDirtyEscape<HTMLElement>(reason.trim() !== "", () => {
    setReason("");
    setRejecting(false);
    focusSoon("next-step");
  });
  const prev = s.prev;
  return (
    <section id="next-step" ref={ref} tabIndex={-1} aria-label={t("orgChange.next.title")} className={css.receipt}>
      <Composer
        layout="inline" headingLevel={3}
        kicker={<>{t("orgChange.subject")} · <span className="code">{d.code}</span></>}
        subtitle={t("orgChange.decide.step", { role, n: s.n, total: s.total })}
        title={t("orgChange.turn", { role })}
        action={{ kind: "orgChange", mode: rejecting ? "reject" : "approve" }}
        tone={rejecting ? "danger" : "primary"}
        pending={decide.isPending}
        loading={closes && access.isPending}
        consequence={rejecting ? t("orgChange.decide.reject.consequence") : s.next ? t("orgChange.decide.approve.next", { role: label(APPROVAL_ROLE, s.next.roleKey) }) : t("orgChange.decide.approve.last", { date: fmtDate(d.effectiveDate < today ? today : d.effectiveDate) })}
        blocked={!settled ? { reason: t("approvals.viewer.changed") } : rejecting && !reason.trim() ? { reason: t("orgChange.decide.reject.needReason") } : undefined}
        onSubmit={() => { if (settled && (!rejecting || reason.trim())) decide.mutate(rejecting ? "REJECTED" : "APPROVED"); }}
        onClose={rejecting ? () => setRejecting(false) : undefined}
        secondary={!rejecting && <Button onClick={() => setRejecting(true)}>{commitLabel({ kind: "orgChange", mode: "reject" })}</Button>}
        error={decide.error} notice={<DecisionRefusal error={decide.error} changeId={d.id} />}
      >
        {rejecting && <>
          <Field label={t("orgChange.decide.reject.reason")} required example={t("orgChange.decide.reject.example")}>
            {(p) => <TextArea {...p} value={reason} onChange={(e) => setReason(e.target.value)} />}
          </Field>
          {armed && <p className="muted" role="status">{t("orgChange.escConfirm")}</p>}
        </>}
        {prev?.memo && <p className="muted">{t("orgChange.decide.prevMemo", { role: label(APPROVAL_ROLE, prev.roleKey), name: actor(prev.decidedByName), memo: prev.memo })}</p>}
        {s.prevByMe && <Banner tone="warn">{t("orgChange.decide.sameDecider")}</Banner>}
        <details>
          <summary>{t("orgChange.decide.note")}</summary>
          <Field label={t("orgChange.decide.note.label", { role })} required={false}>
            {(p) => <TextArea {...p} value={comment} onChange={(e) => setComment(e.target.value)} />}
          </Field>
        </details>
      </Composer>
    </section>
  );
}

/** A refused decision; one the tenant guards with a passkey is taken in Approvals, which asks for it, and this route cannot. */
export function DecisionRefusal({ error, changeId }: { error: unknown; changeId: string }) {
  const passkey = error instanceof ApiError && error.code === "passkey_step_up_required";
  return (
    <CommandError error={error} own={(code) => code === "passkey_step_up_required" ? t("orgChange.decide.passkeyInInbox") : undefined}>
      {passkey && <Link to="/approvals/$approvalId" params={{ approvalId: `org_change:${changeId}` }} className="link">{t("orgChange.decide.openInInbox")}</Link>}
    </CommandError>
  );
}

/** The next change waiting on an approval that this person did not draft (the queue continues here). */
function NextApproval({ exclude }: { exclude: string }) {
  const q = useQuery(changesByStatusQuery(["IN_APPROVAL"], { limit: 20 }));
  const self = me();
  const next = q.data?.items.find((c) => c.id !== exclude && c.draftedBy !== self);
  if (!next) return null;
  return <Link to="/org/changes/$id" params={{ id: next.id }} className="btn">{t("orgChange.decided.openNext")}</Link>;
}

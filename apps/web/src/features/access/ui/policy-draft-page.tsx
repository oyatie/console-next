// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { get } from "../../../lib/query";
import { versionToSend } from "../../../lib/record-versions";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { AccessGate } from "../../../reference/authz/ui/access-gate";
import { Button } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { Chip } from "../../../ui/chip";
import { Field, TextInput } from "../../../ui/field/field";
import { GateRail } from "../../../ui/gate-rail";
import { KeyValue } from "../../../ui/key-value/key-value";
import { DocumentDecision } from "../../../ui/patterns/document-decision";
import { SelectField } from "../../../ui/select/select-field";
import {
  POLICY_READS,
  policyDraftQuery,
  reviewPolicyDraft,
  submitPolicyDraft,
  updatePolicyDraft,
  validatePolicyDraft,
  type PolicyDraftRecord,
  type PolicyNoCodeBlocks,
} from "../api/policy";
import { draftActionsState, draftLifecycleRail, policyStatusTone } from "../domain/policy-lifecycle";
import { incomplete, type Conditions } from "../domain/policy-conditions";
import { PolicyConditions } from "./policy-conditions";
import { PolicySimulation } from "./policy-simulation";
import { PolicyDraftConfirmDialog, type PolicyDraftConfirmAction } from "./policy-draft-confirm";
import { policyEffectLabel, policyLifecycleStepLabel, policyStatusLabel } from "../present";
import s from "./access.module.css";

const route = getRouteApi("/app/access/policies/$draftId");

const sameContent = (a: PolicyDraftRecord, b: PolicyDraftRecord) =>
  a.title === b.title && JSON.stringify(a.normalized_row) === JSON.stringify(b.normalized_row);

export function PolicyDraftPage() {
  const { draftId } = route.useParams();
  return (
    <AccessGate domain="access" level="edit" tenant>
      <PolicyDraftWorkspace key={draftId} draftId={draftId} />
    </AccessGate>
  );
}

function PolicyDraftWorkspace({ draftId }: { draftId: string }) {
  const lifecycleEnabled = useReleaseToggle("policy-lifecycle");
  const me = useQuery(get("/api/v1/users/me"));
  const q = useQuery(policyDraftQuery(draftId));
  // A background refetch must never silently retarget an edit or confirmation.
  const [snapshot, setSnapshot] = useState<typeof q.data>();
  const draft = snapshot ?? q.data;
  const capture = () => setSnapshot(draft);
  const stale = snapshot && snapshot.updated_at !== q.data?.updated_at;
  const version = () => versionToSend("policy/drafts/" + draftId, draft?.updated_at ?? "", ["draft"]);

  const [title, setTitle] = useState<string | null>(null);
  const [note, setNote] = useState("");
  const [effect, setEffect] = useState<"permit" | "forbid" | null>(null);
  const [action, setAction] = useState<PolicyNoCodeBlocks["action"] | null>(null);
  const [resourceType, setResourceType] = useState<string | null>(null);
  const [reviewNote, setReviewNote] = useState("");
  const [confirmAction, setConfirmAction] = useState<PolicyDraftConfirmAction | null>(null);
  const [conditions, setConditions] = useState<Conditions | null>(null);
  const rows = conditions ?? draft?.normalized_row?.conditions ?? [];
  const dirty = conditions !== null || title !== null || effect !== null || action !== null || resourceType !== null || Boolean(note.trim());

  const curTitle = title ?? draft?.title ?? "";
  const curEffect = effect ?? draft?.normalized_row?.effect ?? "permit";
  const curAction = action ?? draft?.normalized_row?.action ?? "view";
  const curResType = resourceType ?? draft?.normalized_row?.resource_type ?? "employee";

  function clearChanges() {
    setSnapshot(undefined);
    setTitle(null);
    setNote("");
    setEffect(null);
    setAction(null);
    setResourceType(null);
    setConditions(null);
    setReviewNote("");
    setConfirmAction(null);
  }

  const saveCmd = useCommand({
    run: (_mode: "save" | "reopen") =>
      updatePolicyDraft(draftId, {
        expected_updated_at: version(),
        title: curTitle.trim(),
        ...(note.trim() ? { author_note: note.trim() } : {}),
        blocks: {
          effect: curEffect,
          action: curAction,
          resource_type: curResType.trim(),
          conditions: rows,
        },
      }),
    invalidates: POLICY_READS,
    settle: true,
    announce: (_, mode) => t(mode === "reopen" ? "accessPolicies.draft.reopened" : "accessPolicies.draft.saved"),
    onSuccess: clearChanges,
  });

  const validateCmd = useCommand({
    run: () => validatePolicyDraft(draftId),
    invalidates: POLICY_READS,
    // Validating moves the version: the next submission must name the one it made.
    settle: true,
    // A review note is about the draft on screen: keep it at the new version only if nobody edited the draft meanwhile.
    onSuccess: validated => setSnapshot(held => held && sameContent(held, validated)
      ? { ...validated, current_user_contributed: held.current_user_contributed } : held),
    announce: () => t("accessPolicies.draft.validated"),
  });

  const submitCmd = useCommand({
    run: () => submitPolicyDraft(draftId, { expected_updated_at: version() }),
    invalidates: POLICY_READS,
    settle: true,
    onSuccess: () => setSnapshot(undefined),
    announce: () => t("accessPolicies.draft.submitted"),
  });

  const reviewCmd = useCommand({
    run: (decision: "approve" | "reject") =>
      reviewPolicyDraft(draftId, { decision, expected_updated_at: version(), ...(reviewNote.trim() ? { note: reviewNote.trim() } : {}) }),
    invalidates: POLICY_READS,
    announce: () => t("accessPolicies.draft.reviewed"),
    settle: true,
    onSuccess: clearChanges,
  });

  function decide(decision: "approve" | "reject") {
    capture();
    if (lifecycleEnabled) setConfirmAction(decision);
    else reviewCmd.mutate(decision);
  }

  const err = reviewCmd.error ?? submitCmd.error ?? validateCmd.error ?? saveCmd.error;
  const actions = draftActionsState(draft, me.data?.id);
  const rail = lifecycleEnabled && draft ? draftLifecycleRail(draft) : null;
  const blocked = Boolean(stale) || !draft?.updated_at || !draft.normalized_row || Boolean(q.error) || incomplete(rows) || !curTitle.trim() || !curResType.trim() || saveCmd.isPending || validateCmd.isPending;
  const canReview = !dirty && !blocked && actions.canReview && Boolean(me.data?.id);

  return (
    <DocumentDecision
      q={q}
      back={{ to: "/access/policies", label: t("accessPolicies.title") }}
      head={{
        title: t("accessPolicies.title"),
        recordTitle: draft?.title,
        meta: draft ? <Chip tone={policyStatusTone(draft.review_status)}>{lifecycleEnabled ? policyStatusLabel(draft.review_status) : draft.review_status}</Chip> : undefined,
      }}
      notes={
        <>
          {rail && (
            <GateRail
              steps={rail.steps.map(step => ({ key: step, label: policyLifecycleStepLabel(step) }))}
              current={rail.current}
              failed={rail.failed}
            />
          )}
          <CommandError error={err} />
        </>
      }
      document={
        <div className={s.stack}>
          <Card title={t("accessPolicies.title")}>
            <div className={s.stack}>
              {draft && (
                <KeyValue
                  items={[
                    { key: "key", label: t("accessPolicies.form.draftKey"), value: draft.draft_key },
                    { key: "status", label: t("accessPolicies.col.status"), value: lifecycleEnabled ? policyStatusLabel(draft.review_status) : draft.review_status },
                    { key: "val", label: t("accessPolicies.draft.validate"), value: lifecycleEnabled ? policyStatusLabel(draft.validation_status) : (draft.validation_status || "—") },
                  ]}
                />
              )}
              {draft && (stale || !draft.normalized_row || draft.validation_errors.length > 0) && (
                <Card title={t("accessPolicies.draft.validationErrors")} level={3} look="outline">
                  <div role="alert">
                    <ul>
                      {stale && <li>{t("accessPolicies.condition.stale")}</li>}
                      {!draft.normalized_row && <li>{t("accessPolicies.condition.invalid")}</li>}
                      {draft.validation_errors.map((message, idx) => (
                        <li key={idx}>{message}</li>
                      ))}
                    </ul>
                  </div>
                </Card>
              )}
              <Field label={t("accessPolicies.form.title")} required>
                {p => <TextInput {...p} value={curTitle} onChange={e => { capture(); setTitle(e.target.value); }} />}
              </Field>
              <ChoiceField
                label={t("accessPolicies.form.effect")}
                required
                value={curEffect}
                onChange={v => { capture(); setEffect(v as "permit" | "forbid"); }}
                options={(["permit", "forbid"] as const).map(value => ({ value, label: policyEffectLabel(value) }))}
              />
              <SelectField
                label={t("accessPolicies.form.action")}
                placeholder={t("accessPolicies.form.action")}
                value={curAction}
                onChange={v => { capture(); setAction(v); }}
                options={[
                  { id: "view", label: "view" },
                  { id: "edit", label: "edit" },
                  { id: "read_field", label: "read_field" },
                  { id: "console:configure", label: "console:configure" },
                  { id: "console:deploy", label: "console:deploy" },
                ]}
              />
              <Field label={t("accessPolicies.form.resourceType")} required>
                {p => <TextInput {...p} value={curResType} onChange={e => { capture(); setResourceType(e.target.value); }} />}
              </Field>
              {draft?.normalized_row && <PolicyConditions rows={rows} onChange={next => { capture(); setConditions(next); }} />}
              <Field label={t("accessPolicies.form.note")} required={false}>
                {p => <TextInput {...p} value={note} onChange={e => { capture(); setNote(e.target.value); }} />}
              </Field>
              <div className={s.actions}>
                <Button variant="secondary" disabled={blocked} pending={saveCmd.isPending} onClick={() => saveCmd.mutate("save")}>
                  {t("accessPolicies.draft.save")}
                </Button>
                <Button variant="secondary" disabled={blocked || dirty} pending={validateCmd.isPending} onClick={() => validateCmd.mutate(undefined)}>
                  {t("accessPolicies.draft.validate")}
                </Button>
                <Button variant="primary" disabled={blocked || dirty || !actions.canSubmit} pending={submitCmd.isPending} onClick={() => { capture(); submitCmd.mutate(undefined); }}>
                  {t("accessPolicies.draft.submit")}
                </Button>
                {lifecycleEnabled && actions.canReopen && (
                  <Button variant="ghost" disabled={blocked || dirty} onClick={() => { capture(); setConfirmAction("reopen"); }}>
                    {t("accessPolicies.draft.reopen")}
                  </Button>
                )}
              </div>
              {(snapshot || saveCmd.error || reviewCmd.error) && !submitCmd.isPending && (
                <div>
                  <Button variant="ghost" disabled={saveCmd.isPending || reviewCmd.isPending}
                    onClick={() => { clearChanges(); saveCmd.reset(); submitCmd.reset(); reviewCmd.reset(); void q.refetch(); }}>
                    {t("accessPolicies.condition.reload")}
                  </Button>
                </div>
              )}
              {dirty && !stale && <div role="status" className="muted t-xs">{t("accessPolicies.condition.saveFirst")}</div>}
              {lifecycleEnabled && draft && !actions.canSubmit && (draft.review_status === "draft" || draft.review_status === "rejected") && (
                <div role="status" className="muted t-xs">{t("accessPolicies.draft.validateFirst")}</div>
              )}
            </div>
          </Card>

          {draft?.generated_policy_text ? (
            <Card title={t("accessPolicies.draft.generatedPolicy")}>
              <pre><code>{draft.generated_policy_text}</code></pre>
            </Card>
          ) : null}

          {draft && <PolicySimulation draft={draft} reload={() => void q.refetch()} account={me.data?.id} disabled={blocked || dirty || draft.validation_status !== "valid"} />}
        </div>
      }
      decisionLabel={t("accessPolicies.draft.approve")}
      decision={
        <Card title={t("accessPolicies.draft.approve")}>
          <div className={s.stack}>
            {draft?.review_status === "review_pending" && actions.isSelfReview && (
              <div role="status" className="muted t-xs">{t("accessPolicies.draft.selfReviewBlocked")}</div>
            )}
            <Field label={t("accessPolicies.draft.reviewNote")} required={false}>
              {p => <TextInput {...p} value={reviewNote} onChange={e => { capture(); setReviewNote(e.target.value); }} />}
            </Field>
            <div className={s.actions}>
              <Button variant="primary" disabled={reviewCmd.isPending || !canReview} onClick={() => decide("approve")}>
                {t("accessPolicies.draft.approve")}
              </Button>
              <Button variant="danger" disabled={reviewCmd.isPending || !canReview} onClick={() => decide("reject")}>
                {t("accessPolicies.draft.reject")}
              </Button>
            </div>
          </div>
          {lifecycleEnabled && confirmAction && (confirmAction === "reopen" ? actions.canReopen && !dirty && !stale : canReview) && (
            <PolicyDraftConfirmDialog
              action={confirmAction}
              pending={reviewCmd.isPending || saveCmd.isPending}
              error={confirmAction === "reopen" ? saveCmd.error : reviewCmd.error}
              onClose={() => setConfirmAction(null)}
              onConfirm={() => (confirmAction === "reopen" ? saveCmd.mutate("reopen") : reviewCmd.mutate(confirmAction))}
            />
          )}
        </Card>
      }
    />
  );
}

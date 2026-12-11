// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { get } from "../../../lib/query";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { AccessGate } from "../../../reference/authz/ui/access-gate";
import { Banner } from "../../../ui/banner/banner";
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
  simulatePolicyDecision,
  submitPolicyDraft,
  updatePolicyDraft,
  validatePolicyDraft,
  type PolicyNoCodeBlocks,
  type PolicySimulationOutcome,
} from "../api/policy";
import { draftActionsState, draftLifecycleRail, policyStatusTone } from "../domain/policy-lifecycle";
import { PolicyDraftConfirmDialog, type PolicyDraftConfirmAction } from "./policy-draft-confirm";
import { policyLifecycleStepLabel, policyStatusLabel } from "../present";
import s from "./access.module.css";

const route = getRouteApi("/app/access/policies/$draftId");

export function PolicyDraftPage() {
  const { draftId } = route.useParams();
  return (
    <AccessGate domain="access" level="edit" tenant>
      <PolicyDraftWorkspace draftId={draftId} />
    </AccessGate>
  );
}

function PolicyDraftWorkspace({ draftId }: { draftId: string }) {
  const lifecycleEnabled = useReleaseToggle("policy-lifecycle");
  const me = useQuery(get("/api/v1/users/me"));
  const org = useQuery(get("/api/v1/org-structure"));
  const q = useQuery(policyDraftQuery(draftId));
  const draft = q.data;

  const [title, setTitle] = useState<string | null>(null);
  const [note, setNote] = useState("");
  const [effect, setEffect] = useState<"permit" | "forbid" | null>(null);
  const [action, setAction] = useState<PolicyNoCodeBlocks["action"] | null>(null);
  const [resourceType, setResourceType] = useState<string | null>(null);
  const [reviewNote, setReviewNote] = useState("");
  const [confirmAction, setConfirmAction] = useState<PolicyDraftConfirmAction | null>(null);
  const [simSubject, setSimSubject] = useState("");
  const [simResource, setSimResource] = useState("res-1");
  const [simOutcome, setSimOutcome] = useState<PolicySimulationOutcome | null>(null);

  const curTitle = title ?? draft?.title ?? "";
  const curEffect = effect ?? draft?.normalized_row?.effect ?? "permit";
  const curAction = action ?? draft?.normalized_row?.action ?? "view";
  const curResType = resourceType ?? draft?.normalized_row?.resource_type ?? "employee";

  const saveCmd = useCommand({
    run: (_mode: "save" | "reopen") =>
      updatePolicyDraft(draftId, {
        title: curTitle.trim(),
        ...(note.trim() ? { author_note: note.trim() } : {}),
        blocks: {
          effect: curEffect,
          action: curAction,
          resource_type: curResType.trim(),
          conditions: draft?.normalized_row?.conditions ?? [],
        },
      }),
    invalidates: POLICY_READS,
    announce: (_, mode) => t(mode === "reopen" ? "accessPolicies.draft.reopened" : "accessPolicies.draft.saved"),
    onSuccess: () => {
      setTitle(null);
      setNote("");
      setEffect(null);
      setAction(null);
      setResourceType(null);
      setConfirmAction(null);
    },
  });

  const validateCmd = useCommand({
    run: () => validatePolicyDraft(draftId),
    invalidates: POLICY_READS,
    announce: () => t("accessPolicies.draft.validated"),
  });

  const submitCmd = useCommand({
    run: () => submitPolicyDraft(draftId),
    invalidates: POLICY_READS,
    announce: () => t("accessPolicies.draft.submitted"),
  });

  const reviewCmd = useCommand({
    run: (decision: "approve" | "reject") =>
      reviewPolicyDraft(draftId, { decision, ...(reviewNote.trim() ? { note: reviewNote.trim() } : {}) }),
    invalidates: POLICY_READS,
    announce: () => t("accessPolicies.draft.reviewed"),
    onSuccess: () => {
      setReviewNote("");
      setConfirmAction(null);
    },
  });

  const simCmd = useCommand({
    run: async () => {
      const res = await simulatePolicyDecision({
        subject: {
          user_id: simSubject.trim() || me.data?.id || "00000000-0000-0000-0000-000000000001",
          org: org.data?.entities[0]?.id || "00000000-0000-0000-0000-000000000001",
          roles: [],
        },
        action: curAction,
        resource: { resource_type: curResType.trim(), resource_id: simResource.trim() || "res-1" },
        include_draft_id: draftId,
      });
      setSimOutcome(res.outcome);
      return res;
    },
  });

  const err = reviewCmd.error ?? submitCmd.error ?? validateCmd.error ?? saveCmd.error ?? simCmd.error;
  const actions = draftActionsState(draft, me.data?.id);
  const rail = lifecycleEnabled && draft ? draftLifecycleRail(draft) : null;
  const legacyCanReview = draft?.review_status === "review_pending";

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
              {draft && draft.validation_errors.length > 0 && (
                <Card title={t("accessPolicies.draft.validationErrors")} level={3} look="outline">
                  <div role="alert">
                    <ul>
                      {draft.validation_errors.map((message, idx) => (
                        <li key={idx}>{message}</li>
                      ))}
                    </ul>
                  </div>
                </Card>
              )}
              <Field label={t("accessPolicies.form.title")} required>
                {p => <TextInput {...p} value={curTitle} onChange={e => setTitle(e.target.value)} />}
              </Field>
              <ChoiceField
                label={t("accessPolicies.form.effect")}
                required
                value={curEffect}
                onChange={v => setEffect(v as "permit" | "forbid")}
                options={[{ value: "permit", label: "permit" }, { value: "forbid", label: "forbid" }]}
              />
              <SelectField
                label={t("accessPolicies.form.action")}
                placeholder={t("accessPolicies.form.action")}
                value={curAction}
                onChange={v => setAction(v)}
                options={[
                  { id: "view", label: "view" },
                  { id: "edit", label: "edit" },
                  { id: "read_field", label: "read_field" },
                  { id: "console:configure", label: "console:configure" },
                  { id: "console:deploy", label: "console:deploy" },
                ]}
              />
              <Field label={t("accessPolicies.form.resourceType")} required>
                {p => <TextInput {...p} value={curResType} onChange={e => setResourceType(e.target.value)} />}
              </Field>
              <Field label={t("accessPolicies.form.note")} required={false}>
                {p => <TextInput {...p} value={note} onChange={e => setNote(e.target.value)} />}
              </Field>
              <div className={s.actions}>
                <Button variant="secondary" pending={saveCmd.isPending} onClick={() => saveCmd.mutate("save")}>
                  {t("accessPolicies.draft.save")}
                </Button>
                <Button variant="secondary" pending={validateCmd.isPending} onClick={() => validateCmd.mutate(undefined)}>
                  {t("accessPolicies.draft.validate")}
                </Button>
                <Button variant="primary" disabled={lifecycleEnabled ? !actions.canSubmit : false} pending={submitCmd.isPending} onClick={() => submitCmd.mutate(undefined)}>
                  {t("accessPolicies.draft.submit")}
                </Button>
                {lifecycleEnabled && actions.canReopen && (
                  <Button variant="ghost" disabled={saveCmd.isPending} onClick={() => setConfirmAction("reopen")}>
                    {t("accessPolicies.draft.reopen")}
                  </Button>
                )}
              </div>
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

          <Card title={t("accessPolicies.draft.simulate")}>
            <div className={s.stack}>
              <Field label={t("accessPolicies.sim.subjectUser")} required={false}>
                {p => <TextInput {...p} value={simSubject} onChange={e => setSimSubject(e.target.value)} />}
              </Field>
              <Field label={t("accessPolicies.sim.resourceId")} required>
                {p => <TextInput {...p} value={simResource} onChange={e => setSimResource(e.target.value)} />}
              </Field>
              <div>
                <Button size="sm" variant="secondary" pending={simCmd.isPending} onClick={() => simCmd.mutate(undefined)}>
                  {t("accessPolicies.draft.simulate")}
                </Button>
              </div>
              {simOutcome && (
                <Banner tone={simOutcome.effect === "allow" ? "ok" : "warn"}>
                  {t("accessPolicies.sim.result", { effect: simOutcome.effect })}
                </Banner>
              )}
            </div>
          </Card>
        </div>
      }
      decisionLabel={t("accessPolicies.draft.approve")}
      decision={
        <Card title={t("accessPolicies.draft.approve")}>
          <div className={s.stack}>
            {lifecycleEnabled && draft?.review_status === "review_pending" && actions.isSelfReview && (
              <div role="status" className="muted t-xs">{t("accessPolicies.draft.selfReviewBlocked")}</div>
            )}
            <Field label={t("accessPolicies.draft.reviewNote")} required={false}>
              {p => <TextInput {...p} value={reviewNote} onChange={e => setReviewNote(e.target.value)} />}
            </Field>
            <div className={s.actions}>
              <Button variant="primary" disabled={reviewCmd.isPending || !(lifecycleEnabled ? actions.canReview : legacyCanReview)} onClick={() => (lifecycleEnabled ? setConfirmAction("approve") : reviewCmd.mutate("approve"))}>
                {t("accessPolicies.draft.approve")}
              </Button>
              <Button variant="danger" disabled={reviewCmd.isPending || !(lifecycleEnabled ? actions.canReview : legacyCanReview)} onClick={() => (lifecycleEnabled ? setConfirmAction("reject") : reviewCmd.mutate("reject"))}>
                {t("accessPolicies.draft.reject")}
              </Button>
            </div>
          </div>
          {lifecycleEnabled && confirmAction && (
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

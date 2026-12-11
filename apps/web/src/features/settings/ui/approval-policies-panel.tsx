// SPDX-License-Identifier: LicenseRef-Proprietary
import { useId, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ApiError } from "@console/api";
import { isMessageId, t } from "@console/i18n";
import { invalidatePaths } from "../../../lib/query";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { ToggleButton } from "../../../ui/button/button";
import { Button } from "../../../ui/button/button-base";
import { Card } from "../../../ui/card/card";
import { NumberField } from "../../../ui/number-field/number-field";
import { SelectField, type SelectOption } from "../../../ui/select/select-field";
import {
  APPROVAL_DOC_CLASSES,
  APPROVAL_POLICIES_PATH,
  approvalPoliciesQuery,
  saveApprovalPolicy,
  type ApprovalDocClass,
  type ApprovalDueMode,
  type ApprovalPolicy,
  type SaveApprovalPolicyRequest,
} from "../api";
import { MAX_POLICY_STEPS } from "../domain/approval-rules";
import { ApprovalPolicyStepsTable, type DraftStep } from "./approval-policy-steps-table";
import s from "./settings-hub.module.css";

const DUE_MODES: readonly ApprovalDueMode[] = ["BUSINESS_DAYS", "LEGAL_DEADLINE"];

type PolicyDraft = {
  due_mode: string;
  default_step_business_days: number;
  allow_return: boolean;
  allow_delegation: boolean;
  steps: DraftStep[];
  /** The version the draft was opened from (0: none saved); a save over a later one is refused. */
  base: number;
};

/** A policy as its editor opens it, or the built-in starting point when none is saved. */
export function policyDraft(policy: ApprovalPolicy | undefined): PolicyDraft {
  if (!policy) {
    return { due_mode: "BUSINESS_DAYS", default_step_business_days: 3, allow_return: true, allow_delegation: true, steps: [], base: 0 };
  }
  return {
    base: policy.version,
    due_mode: policy.due_mode,
    default_step_business_days: policy.default_step_business_days,
    allow_return: policy.allow_return,
    allow_delegation: policy.allow_delegation,
    steps: policy.steps.map((step) => ({
      localId: step.id,
      step_order: step.step_order,
      step_kind: step.step_kind,
      resolver_kind: step.resolver_kind,
      role_key: step.role_key,
      user_id: step.user_id,
      business_days_override: step.business_days_override,
      allow_acting_head: step.allow_acting_head,
      co_head_rule: step.co_head_rule,
    })),
  };
}

function reindexSteps(steps: DraftStep[]): DraftStep[] {
  return steps.map((step, idx) => ({ ...step, step_order: idx + 1 }));
}

export function policySaveBody(draft: PolicyDraft): SaveApprovalPolicyRequest {
  return {
    due_mode: draft.due_mode,
    default_step_business_days: draft.default_step_business_days,
    allow_return: draft.allow_return,
    allow_delegation: draft.allow_delegation,
    steps: reindexSteps(draft.steps).map(({ localId: _id, ...step }) => ({
      ...step,
      role_key: step.resolver_kind === "GRANT_HOLDER" ? (step.role_key?.trim() || null) : null,
      user_id: step.resolver_kind === "NAMED_USER" ? (step.user_id?.trim() || null) : null,
    })),
    expected_version: draft.base,
  };
}

const ownError = (code: string) => {
  const id = `settingsHub.error.${code}`;
  return isMessageId(id) ? t(id) : undefined;
};

function docClassLabel(docClass: string): string {
  const id = `settingsHub.approvalPolicy.docClass.${docClass}`;
  return isMessageId(id) ? t(id) : docClass;
}

export function ApprovalPoliciesPanel() {
  const enabled = useReleaseToggle("approval-policies-ui");
  const q = useQuery({ ...approvalPoliciesQuery, enabled });
  if (!enabled) return null;
  return (
    <QueryState q={q} inline own={ownError}>
      {(data) => <ApprovalPoliciesEditor items={data.items} canManage={data.can_manage} />}
    </QueryState>
  );
}

export function ApprovalPoliciesEditor({
  items,
  canManage,
}: {
  items: readonly ApprovalPolicy[];
  canManage: boolean;
}) {
  const daysFieldId = useId();
  const [selectedClass, setSelectedClass] = useState<ApprovalDocClass>("org_structure");
  const [drafts, setDrafts] = useState<Partial<Record<string, PolicyDraft>>>({});
  const [savedNotice, setSavedNotice] = useState<string | null>(null);
  const [stepSeq, setStepSeq] = useState(1);

  const activePolicy = items.find((item) => item.doc_class === selectedClass) ?? items[0];
  const currentClass = activePolicy?.doc_class ?? selectedClass;
  const draft = drafts[currentClass] ?? policyDraft(activePolicy);
  const qc = useQueryClient();

  const updateDraft = (updater: (prev: PolicyDraft) => PolicyDraft) => {
    setSavedNotice(null);
    setDrafts((prev) => ({
      ...prev,
      [currentClass]: updater(prev[currentClass] ?? draft),
    }));
  };

  const saveCmd = useCommand({
    run: () => saveApprovalPolicy(currentClass, policySaveBody(draft)),
    invalidates: [APPROVAL_POLICIES_PATH],
    onSuccess: (saved) => {
      setDrafts((prev) => ({ ...prev, [saved.doc_class]: policyDraft(saved) }));
      setSavedNotice(t("settingsHub.approvalPolicy.saved", {
        docClass: docClassLabel(saved.doc_class),
        version: saved.version,
      }));
    },
  });

  const addStep = () => {
    if (draft.steps.length >= MAX_POLICY_STEPS) return;
    const id = `new-step-${stepSeq}`;
    setStepSeq((n) => n + 1);
    updateDraft((prev) => ({
      ...prev,
      steps: reindexSteps([
        ...prev.steps,
        {
          localId: id,
          step_order: prev.steps.length + 1,
          step_kind: "APPROVE",
          resolver_kind: "ORG_UNIT_HEAD",
          role_key: null,
          user_id: null,
          business_days_override: null,
          allow_acting_head: true,
          co_head_rule: "ANY",
        },
      ]),
    }));
  };

  const patchStep = (localId: string, patch: Partial<DraftStep>) => {
    updateDraft((prev) => ({
      ...prev,
      steps: prev.steps.map((step) => (step.localId === localId ? { ...step, ...patch } : step)),
    }));
  };

  const moveStep = (index: number, delta: -1 | 1) => {
    const target = index + delta;
    if (target < 0 || target >= draft.steps.length) return;
    updateDraft((prev) => {
      const next = [...prev.steps];
      const [moved] = next.splice(index, 1);
      if (moved) next.splice(target, 0, moved);
      return { ...prev, steps: reindexSteps(next) };
    });
  };

  const removeStep = (localId: string) => {
    updateDraft((prev) => ({
      ...prev,
      steps: reindexSteps(prev.steps.filter((step) => step.localId !== localId)),
    }));
  };

  const docClassOptions: SelectOption[] = APPROVAL_DOC_CLASSES.map((dc) => ({
    id: dc,
    label: docClassLabel(dc),
  }));
  const dueModeOptions: SelectOption[] = DUE_MODES.map((mode) => ({
    id: mode,
    label: t(`settingsHub.approvalPolicy.dueMode.${mode}`),
  }));

  return (
    <Card
      title={t("settingsHub.approvalPolicy.title")}
      meta={
        <bdi>
          {activePolicy?.configured
            ? t("settingsHub.approvalPolicy.versionBadge", { version: activePolicy.version })
            : t("settingsHub.approvalPolicy.defaultBadge")}
        </bdi>
      }
    >
      <div className={s.stack}>
        <div className={s.scopeBar}>
          <SelectField
            label={t("settingsHub.approvalPolicy.docClassLabel")}
            options={docClassOptions}
            value={currentClass}
            onChange={(next) => {
              if ((APPROVAL_DOC_CLASSES as readonly string[]).includes(next)) {
                setSelectedClass(next as ApprovalDocClass);
                setSavedNotice(null);
              }
            }}
            placeholder={t("settingsHub.approvalPolicy.docClassLabel")}
          />
          <SelectField
            label={t("settingsHub.approvalPolicy.dueModeLabel")}
            options={dueModeOptions}
            value={draft.due_mode}
            onChange={(next) => {
              if ((DUE_MODES as readonly string[]).includes(next)) {
                updateDraft((prev) => ({ ...prev, due_mode: next as ApprovalDueMode }));
              }
            }}
            placeholder={t("settingsHub.approvalPolicy.dueModeLabel")}
          />
          <div className={s.fieldGroup}>
            <label htmlFor={daysFieldId}>{t("settingsHub.approvalPolicy.businessDaysLabel")}</label>
            <NumberField
              id={daysFieldId}
              variant="integer"
              min={1}
              max={30}
              step={1}
              useGrouping={false}
              unit={t("settingsHub.approvalPolicy.businessDaysUnit")}
              disabled={!canManage}
              value={draft.default_step_business_days}
              onChange={(_, numeric) => {
                if (numeric != null && Number.isInteger(numeric)) {
                  updateDraft((prev) => ({ ...prev, default_step_business_days: numeric }));
                }
              }}
            />
          </div>
        </div>

        <div className={s.fieldGroup}>
          <bdi>{t("settingsHub.approvalPolicy.flagsLabel")}</bdi>
          <div className={s.chips} role="group" aria-label={t("settingsHub.approvalPolicy.flagsLabel")}>
            <ToggleButton size="sm" pressed={draft.allow_return} disabled={!canManage} onClick={() => updateDraft((prev) => ({ ...prev, allow_return: !prev.allow_return }))}>
              {t("settingsHub.approvalPolicy.allowReturn")}
            </ToggleButton>
            <ToggleButton size="sm" pressed={draft.allow_delegation} disabled={!canManage} onClick={() => updateDraft((prev) => ({ ...prev, allow_delegation: !prev.allow_delegation }))}>
              {t("settingsHub.approvalPolicy.allowDelegation")}
            </ToggleButton>
          </div>
        </div>

        <div className={s.row}>
          <bdi>{t("settingsHub.approvalPolicy.stepsTitle")}</bdi>
          {canManage && (
            <Button size="sm" variant="secondary" disabled={draft.steps.length >= MAX_POLICY_STEPS} onClick={addStep}>
              {t("settingsHub.approvalPolicy.addStep")}
            </Button>
          )}
        </div>
        {canManage && draft.steps.length >= MAX_POLICY_STEPS && (
          <div className="muted" data-steps-cap=""><bdi>{t("settingsHub.approvalPolicy.stepsCap", { max: MAX_POLICY_STEPS })}</bdi></div>
        )}

        <ApprovalPolicyStepsTable steps={draft.steps} canManage={canManage} readers={currentClass !== "org_structure"} onPatchStep={patchStep} onMoveStep={moveStep} onRemoveStep={removeStep} />

        <CommandError error={saveCmd.error} own={ownError} />
        {saveCmd.error instanceof ApiError && saveCmd.error.code === "stale_revision" && (
          <div>
            <Button
              onClick={() => {
                // Drop this draft and read the policy another editor saved.
                setDrafts((prev) => ({ ...prev, [currentClass]: undefined }));
                saveCmd.reset();
                void Promise.all(invalidatePaths(qc, [APPROVAL_POLICIES_PATH]));
              }}
            >
              {t("settingsHub.approvalPolicy.reload")}
            </Button>
          </div>
        )}
        {savedNotice && <div role="status"><bdi>{savedNotice}</bdi></div>}

        {canManage && (
          <div>
            <Button variant="primary" disabled={saveCmd.isPending} onClick={() => saveCmd.mutate(undefined)}>
              {t("settingsHub.approvalPolicy.save")}
            </Button>
          </div>
        )}
      </div>
    </Card>
  );
}

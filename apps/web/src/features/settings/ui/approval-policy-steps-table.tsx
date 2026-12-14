// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { domainText, levelText } from "../../../reference/authz/present";
import { ToggleButton } from "../../../ui/button/button";
import { Button } from "../../../ui/button/button-base";
import { NumberField } from "../../../ui/number-field/number-field";
import { SelectField, type SelectOption } from "../../../ui/select/select-field";
import { Table } from "../../../ui/table";
import type {
  ApprovalResolverKind,
  ApprovalStepKind,
  CoHeadRule,
} from "../api";
import { accessCatalogQuery } from "../api";
import type { DraftStep } from "../domain/approval-policy-draft";
import { grantKeys } from "../domain/approval-rules";
import { ApproverPick } from "./approver-pick";
import s from "./settings-hub.module.css";


const STEP_KINDS: readonly ApprovalStepKind[] = ["APPROVE", "AGREE", "REFERENCE"];
const RESOLVER_KINDS: readonly ApprovalResolverKind[] = [
  "ORG_UNIT_HEAD",
  "PARENT_UNIT_HEAD",
  "WORKPLACE_HEAD",
  "GRANT_HOLDER",
  "NAMED_USER",
];
const CO_HEAD_RULES: readonly CoHeadRule[] = ["ANY", "ALL"];

function formatStepOrder(order: number): string {
  return `#${order}`;
}

export function ApprovalPolicyStepsTable({
  steps,
  canManage,
  readers = true,
  onPatchStep,
  onMoveStep,
  onRemoveStep,
}: {
  steps: readonly DraftStep[];
  canManage: boolean;
  /** Whether the route can name a Reference step (an org change routes deciders only). */
  readers?: boolean;
  onPatchStep: (localId: string, patch: Partial<DraftStep>) => void;
  onMoveStep: (index: number, delta: -1 | 1) => void;
  onRemoveStep: (localId: string) => void;
}) {
  const stepKindOptions: SelectOption[] = STEP_KINDS.filter((kind) => readers || kind !== "REFERENCE").map((kind) => ({
    id: kind,
    label: t(`settingsHub.approvalPolicy.stepKind.${kind}`),
  }));
  const resolverOptions: SelectOption[] = RESOLVER_KINDS.map((kind) => ({
    id: kind,
    label: t(`settingsHub.approvalPolicy.resolver.${kind}`),
  }));
  const coHeadOptions: SelectOption[] = CO_HEAD_RULES.map((rule) => ({
    id: rule,
    label: t(`settingsHub.approvalPolicy.coHead.${rule}`),
  }));

  const catalog = useQuery(accessCatalogQuery);
  const grantOptions: SelectOption[] = (catalog.data ? grantKeys(catalog.data) : []).map((g) => ({ id: g.key, label: `${domainText(g.domain)} · ${levelText(g.level)}` }));
  // A saved key the catalog no longer offers stays visible as written, so the server's refusal has something to point at.
  const grantChoices = (key: string | null | undefined) => (key && !grantOptions.some((o) => o.id === key) ? [...grantOptions, { id: key, label: key }] : grantOptions);

  // A viewer who cannot manage policies reads each value; a select would take a pick it then drops.
  const shown = (options: SelectOption[], value: string | null | undefined) => <bdi>{options.find((o) => o.id === value)?.label ?? (value || "—")}</bdi>;

  if (steps.length === 0) {
    return <div className="muted"><bdi>{t("settingsHub.approvalPolicy.emptySteps")}</bdi></div>;
  }

  return (
    <>
      {steps.some((step) => step.resolver_kind === "GRANT_HOLDER") && (
        <div className="muted"><bdi>{t("settingsHub.approvalPolicy.grantKeyHelp")}</bdi></div>
      )}
      <Table<DraftStep>
        label={t("settingsHub.approvalPolicy.stepsTitle")}
        rows={[...steps]}
        rowId={(step) => step.localId}
        density="compact"
        mobileLayout="compact"
        columns={[
          {
            header: t("settingsHub.approvalPolicy.stepOrderCol"),
            card: "title",
            cell: (step) => <bdi>{formatStepOrder(step.step_order)}</bdi>,
          },
          {
            header: t("settingsHub.approvalPolicy.stepKindCol"),
            card: "status",
            cell: (step) => !canManage ? shown(stepKindOptions, step.step_kind) : (
              <SelectField
                label={t("settingsHub.approvalPolicy.stepKindCol")}
                hideLabel
                options={stepKindOptions}
                value={step.step_kind}
                onChange={(next) => {
                  if ((STEP_KINDS as readonly string[]).includes(next)) {
                    onPatchStep(step.localId, { step_kind: next as ApprovalStepKind });
                  }
                }}
                placeholder={t("settingsHub.approvalPolicy.stepKindCol")}
              />
            ),
          },
          {
            header: t("settingsHub.approvalPolicy.resolverCol"),
            card: "fact",
            cell: (step) => !canManage ? shown(resolverOptions, step.resolver_kind) : (
              <SelectField
                label={t("settingsHub.approvalPolicy.resolverCol")}
                hideLabel
                options={resolverOptions}
                value={step.resolver_kind}
                onChange={(next) => {
                  if ((RESOLVER_KINDS as readonly string[]).includes(next)) {
                    const resolver = next as ApprovalResolverKind;
                    onPatchStep(step.localId, {
                      resolver_kind: resolver,
                      role_key: resolver === "GRANT_HOLDER" ? (step.role_key ?? "") : null,
                      user_id: resolver === "NAMED_USER" ? step.user_id : null,
                    });
                  }
                }}
                placeholder={t("settingsHub.approvalPolicy.resolverCol")}
              />
            ),
          },
          {
            header: t("settingsHub.approvalPolicy.targetCol"),
            card: "fact",
            cell: (step) =>
              step.resolver_kind === "GRANT_HOLDER" ? !canManage ? shown(grantChoices(step.role_key), step.role_key) : (
                <SelectField
                  label={t("settingsHub.approvalPolicy.grantKeyLabel")}
                  hideLabel
                  options={grantChoices(step.role_key)}
                  value={step.role_key || null}
                  onChange={(next) => onPatchStep(step.localId, { role_key: next })}
                  placeholder={t("settingsHub.approvalPolicy.grantKeyLabel")}
                  error={catalog.isError ? t("settingsHub.approvalPolicy.grantKeysFailed") : undefined}
                />
              ) : step.resolver_kind === "NAMED_USER" ? (
                <ApproverPick
                  label={t("settingsHub.approvalPolicy.namedUserLabel")}
                  hideLabel
                  readOnly={!canManage}
                  value={step.user_id || null}
                  onChange={(id) => onPatchStep(step.localId, { user_id: id })}
                />
              ) : (
                <bdi>—</bdi>
              ),
          },
          {
            header: t("settingsHub.approvalPolicy.daysOverrideCol"),
            card: "fact",
            cell: (step) => (
              <NumberField
                aria-label={t("settingsHub.approvalPolicy.daysOverrideCol")}
                variant="integer"
                min={1}
                max={30}
                step={1}
                useGrouping={false}
                disabled={!canManage}
                value={step.business_days_override ?? ""}
                onChange={(raw, numeric) =>
                  onPatchStep(step.localId, {
                    business_days_override: raw.trim() === "" ? null : numeric,
                  })
                }
              />
            ),
          },
          {
            header: t("settingsHub.approvalPolicy.headOptionsCol"),
            card: "fact",
            cell: (step) => (
              <div className={s.chips}>
                <ToggleButton
                  size="sm"
                  pressed={step.allow_acting_head}
                  disabled={!canManage}
                  onClick={() => onPatchStep(step.localId, { allow_acting_head: !step.allow_acting_head })}
                >
                  {t("settingsHub.approvalPolicy.actingHead")}
                </ToggleButton>
                {!canManage ? shown(coHeadOptions, step.co_head_rule) : (
                  <SelectField
                    label={t("settingsHub.approvalPolicy.headOptionsCol")}
                    hideLabel
                    options={coHeadOptions}
                    value={step.co_head_rule}
                    onChange={(next) => {
                      if ((CO_HEAD_RULES as readonly string[]).includes(next)) {
                        onPatchStep(step.localId, { co_head_rule: next as CoHeadRule });
                      }
                    }}
                    placeholder={t("settingsHub.approvalPolicy.headOptionsCol")}
                  />
                )}
              </div>
            ),
          },
          {
            header: t("settingsHub.reasons.actionsCol"),
            type: "action",
            card: "action",
            cell: (step) => {
              const idx = steps.findIndex((item) => item.localId === step.localId);
              return (
                <div className={s.actions}>
                  <Button size="sm" variant="ghost" disabled={!canManage || idx <= 0} onClick={() => onMoveStep(idx, -1)}>
                    {t("settingsHub.approvalPolicy.moveUp")}
                  </Button>
                  <Button size="sm" variant="ghost" disabled={!canManage || idx >= steps.length - 1} onClick={() => onMoveStep(idx, 1)}>
                    {t("settingsHub.approvalPolicy.moveDown")}
                  </Button>
                  <Button size="sm" variant="ghost" disabled={!canManage} onClick={() => onRemoveStep(step.localId)}>
                    {t("settingsHub.approvalPolicy.removeStep")}
                  </Button>
                </div>
              );
            },
          },
        ]}
      />
    </>
  );
}

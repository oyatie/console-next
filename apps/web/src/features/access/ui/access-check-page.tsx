// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { get } from "../../../lib/query";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { AccessGate } from "../../../reference/authz/ui/access-gate";
import { orgStructureRef } from "../../../reference/entity/api";
import { personLabel } from "../../../reference/person/present";
import { Button } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { Field, TextInput } from "../../../ui/field/field";
import { FormPattern } from "../../../ui/patterns/form";
import { SelectField } from "../../../ui/select/select-field";
import { accountsQuery, catalogQuery, effectiveQuery, grantsQuery, rolesQuery, type Account } from "../api";
import {
  authorizePolicyBulk,
  authorizePolicyPoint,
  DENY_SIMULATION_OUTCOME,
  policyCatalogQuery,
  policyDraftsQuery,
  simulatePolicyDecision,
} from "../api/policy";
import { mergeRoleInputs, STANDARD_ACTIONS, type StandardAction } from "../domain/analyzer";
import { flatten, scopeKind, type OrgNode } from "../domain/scope";
import { AccessCheckBreakdown, type MatrixRow, type PointVerdict } from "./access-check-breakdown";
import { AccessCheckSubject } from "./access-check-subject";
import { AccessNavTabs } from "./access-head";
import { useReasons } from "./use-reasons";
import s from "./access.module.css";

export function AccessCheckPage() {
  return (
    <AccessGate domain="access" level="edit" tenant>
      <AccessCheckWorkspace />
    </AccessGate>
  );
}

function AccessCheckWorkspace() {
  const analyzerEnabled = useReleaseToggle("access-analyzer");
  const me = useQuery(get("/api/v1/users/me"));
  const org = useQuery(orgStructureRef);
  const accountsQ = useQuery(accountsQuery);
  const rolesQ = useQuery(rolesQuery);
  const catalogQ = useQuery({ ...catalogQuery, enabled: analyzerEnabled });
  const policyCatalogQ = useQuery({ ...policyCatalogQuery, enabled: analyzerEnabled });
  const policyDraftsQ = useQuery({ ...policyDraftsQuery, enabled: analyzerEnabled });
  const reasons = useReasons();

  const [pickedAccount, setPickedAccount] = useState<Account | null>(null);
  const [pickedOrgId, setPickedOrgId] = useState("");
  const [roleOverride, setRoleOverride] = useState<string[] | null>(null);
  const [showDirect, setShowDirect] = useState(false);
  const [directAccountId, setDirectAccountId] = useState("");
  const [directOrgId, setDirectOrgId] = useState("");
  const [customRolesInput, setCustomRolesInput] = useState("");
  const [draftId, setDraftId] = useState("");
  const [resourceType, setResourceType] = useState("employee");
  const [resourceId, setResourceId] = useState("emp-1");
  const [action, setAction] = useState<StandardAction>("view");
  const [pointResult, setPointResult] = useState<PointVerdict | null>(null);
  const [bulkResults, setBulkResults] = useState<MatrixRow[]>([]);

  const accounts = accountsQ.data?.items ?? [];
  const roles = rolesQ.data?.items ?? [];
  const roots = (org.data?.entities ?? []) as OrgNode[];
  const orgNodes = flatten(roots);
  const policyCatalog = policyCatalogQ.data ?? [];
  const policyDrafts = policyDraftsQ.data ?? [];

  const effectiveUser = directAccountId.trim() || pickedAccount?.id || me.data?.id || "";
  const effectiveOrg = directOrgId.trim() || pickedOrgId || roots[0]?.id || "";
  const effective = useQuery({ ...effectiveQuery(effectiveUser), enabled: analyzerEnabled && Boolean(effectiveUser) });
  const grantsQ = useQuery({ ...grantsQuery({ account_id: effectiveUser }), enabled: Boolean(effectiveUser) });

  const selectedAccount = directAccountId.trim()
    ? accounts.find((a) => a.id === directAccountId.trim())
    : pickedAccount ?? accounts.find((a) => a.id === effectiveUser);
  const accountRoles = [...new Set((grantsQ.data?.items ?? []).map((g) => g.role_name_ko))];
  const activeRoles = roleOverride ?? accountRoles;
  const effectiveRoles = mergeRoleInputs(activeRoles, customRolesInput);

  const selectedOrgNode = orgNodes.find(({ node }) => node.id === effectiveOrg)?.node;
  const orgLabel = selectedOrgNode
    ? `${t(`access.scope.kind.${scopeKind(selectedOrgNode.kind)}`)} · ${selectedOrgNode.name}`
    : effectiveOrg || "—";
  const subjectLabel = selectedAccount ? personLabel(selectedAccount, accounts).text : effectiveUser || "—";
  const activeDraftId = analyzerEnabled ? draftId : "";
  const selectedDraft = activeDraftId ? policyDrafts.find((d) => d.id === activeDraftId) : undefined;
  const availableRoles = roles.filter((r) => !activeRoles.includes(r.name_ko));

  const singleCmd = useCommand({
    run: async () => {
      const res = activeDraftId
        ? await simulatePolicyDecision({
            subject: { user_id: effectiveUser, org: effectiveOrg, roles: effectiveRoles },
            action,
            resource: { resource_type: resourceType.trim(), resource_id: resourceId.trim() },
            include_draft_id: activeDraftId,
          })
        : await authorizePolicyPoint({
            user_id: effectiveUser,
            org: effectiveOrg,
            roles: effectiveRoles,
            action,
            resource_type: resourceType.trim(),
            resource_id: resourceId.trim(),
          });
      setPointResult({
        outcome: res.outcome,
        action,
        resourceType: resourceType.trim(),
        resourceId: resourceId.trim(),
        draftTitle: selectedDraft?.title,
      });
      return res;
    },
  });

  const bulkCmd = useCommand({
    run: async () => {
      if (activeDraftId) {
        const rows = await Promise.all(
          STANDARD_ACTIONS.map(async (act) => {
            const res = await simulatePolicyDecision({
              subject: { user_id: effectiveUser, org: effectiveOrg, roles: effectiveRoles },
              action: act,
              resource: { resource_type: resourceType.trim(), resource_id: resourceId.trim() },
              include_draft_id: activeDraftId,
            });
            return { action: act, outcome: res.outcome };
          }),
        );
        setBulkResults(rows);
        return rows;
      }
      const res = await authorizePolicyBulk({
        user_id: effectiveUser,
        org: effectiveOrg,
        roles: effectiveRoles,
        resource_type: resourceType.trim(),
        resource_id: resourceId.trim(),
        actions: [...STANDARD_ACTIONS],
      });
      setBulkResults(
        STANDARD_ACTIONS.map((act, idx) => ({
          action: act,
          outcome: res.decisions[idx] ?? DENY_SIMULATION_OUTCOME,
        })),
      );
      return res;
    },
  });

  const err = singleCmd.error ?? bulkCmd.error;

  return (
    <FormPattern
      q={me}
      tabs={<AccessNavTabs failed={Boolean(me.error)} />}
      head={{ title: t("accessCheck.title") }}
      notice={<CommandError error={err} />}
      onSubmit={() => {
        if (!effectiveUser || !effectiveOrg) return;
        singleCmd.mutate(undefined);
      }}
      sections={
        <div className={s.stack}>
          <AccessCheckSubject
            accounts={accounts}
            accountsLoading={accountsQ.isFetching}
            selectedAccount={selectedAccount}
            subjectLabel={subjectLabel}
            onPickAccount={(account) => {
              setPickedAccount(account);
              setDirectAccountId("");
              setRoleOverride(null);
            }}
            orgNodes={orgNodes}
            effectiveOrg={effectiveOrg}
            onPickOrg={(id) => {
              setPickedOrgId(id);
              setDirectOrgId("");
            }}
            availableRoles={availableRoles}
            activeRoles={activeRoles}
            accountRolesCount={accountRoles.length}
            isRoleOverride={roleOverride !== null}
            onAddRole={(roleName) => roleName && setRoleOverride([...new Set([...activeRoles, roleName])])}
            onRemoveRole={(roleName) => setRoleOverride(activeRoles.filter((r) => r !== roleName))}
            onResetRoles={() => setRoleOverride(null)}
            onClearRoles={() => setRoleOverride([])}
            showDirect={showDirect}
            onToggleDirect={() => setShowDirect((v) => !v)}
            directAccountId={directAccountId}
            onDirectAccountId={setDirectAccountId}
            directOrgId={directOrgId}
            onDirectOrgId={setDirectOrgId}
            customRolesInput={customRolesInput}
            onCustomRolesInput={setCustomRolesInput}
          />

          <Card title={t("accessCheck.section.target")}>
            <div className={s.two}>
              <SelectField
                label={t("accessCheck.action")}
                placeholder={t("accessCheck.action")}
                value={action}
                onChange={(v) => setAction(v as StandardAction)}
                options={STANDARD_ACTIONS.map((a) => ({ id: a, label: t(`accessCheck.action.${a}`) }))}
              />
              {analyzerEnabled && (
                <SelectField
                  label={t("accessCheck.draftLabel")}
                  placeholder={t("accessCheck.draftLive")}
                  required={false}
                  value={draftId}
                  onChange={setDraftId}
                  options={[
                    { id: "", label: t("accessCheck.draftLive") },
                    ...policyDrafts.map((d) => ({
                      id: d.id,
                      label: t("accessCheck.draftOption", { title: d.title }),
                    })),
                  ]}
                />
              )}
              <Field label={t("accessCheck.resourceType")} required>
                {(p) => <TextInput {...p} value={resourceType} onChange={(e) => setResourceType(e.target.value)} />}
              </Field>
              <Field label={t("accessCheck.resourceId")} required>
                {(p) => <TextInput {...p} value={resourceId} onChange={(e) => setResourceId(e.target.value)} />}
              </Field>
            </div>
          </Card>

          <AccessCheckBreakdown
            accountId={effectiveUser}
            subjectLabel={subjectLabel}
            orgLabel={orgLabel}
            pointResult={pointResult}
            bulkResults={bulkResults}
            policyCatalog={policyCatalog}
            policyDrafts={policyDrafts}
            effective={effective}
            grants={grantsQ.data?.items ?? []}
            accounts={accounts}
            domainOrder={catalogQ.data?.domains.map((d) => d.domain) ?? []}
            roots={roots}
            reasonCodes={reasons.codes}
            showRbacBreakdown={analyzerEnabled}
          />
        </div>
      }
      actions={
        <div className={s.actions}>
          <Button
            type="button"
            variant="secondary"
            disabled={!effectiveUser || !effectiveOrg || bulkCmd.isPending}
            onClick={() => bulkCmd.mutate(undefined)}
          >
            {t("accessCheck.runBulk")}
          </Button>
          <Button
            type="submit"
            variant="primary"
            disabled={!effectiveUser || !effectiveOrg || singleCmd.isPending}
          >
            {t("accessCheck.runSingle")}
          </Button>
        </div>
      }
    />
  );
}

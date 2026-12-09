// SPDX-License-Identifier: LicenseRef-Proprietary
import { ChevronDown, ChevronRight } from "lucide-react";
import { t } from "@console/i18n";
import { personLabel } from "../../../reference/person/present";
import { PersonLabel } from "../../../reference/person/ui/person-label";
import { Button } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { Field, TextInput } from "../../../ui/field/field";
import { KeyValue } from "../../../ui/key-value/key-value";
import { SelectField } from "../../../ui/select/select-field";
import { TagGroup } from "../../../ui/tag-group/tag-group";
import type { AccessRole, Account } from "../api";
import { scopeKind, type OrgNode } from "../domain/scope";
import s from "./access.module.css";

export function AccessCheckSubject({
  accounts,
  accountsLoading,
  selectedAccount,
  subjectLabel,
  onPickAccount,
  orgNodes,
  effectiveOrg,
  onPickOrg,
  availableRoles,
  activeRoles,
  accountRolesCount,
  isRoleOverride,
  onAddRole,
  onRemoveRole,
  onResetRoles,
  onClearRoles,
  showDirect,
  onToggleDirect,
  directAccountId,
  onDirectAccountId,
  directOrgId,
  onDirectOrgId,
  customRolesInput,
  onCustomRolesInput,
}: {
  accounts: readonly Account[];
  accountsLoading: boolean;
  selectedAccount: Account | undefined;
  subjectLabel: string;
  onPickAccount: (account: Account) => void;
  orgNodes: readonly { node: OrgNode; depth: number }[];
  effectiveOrg: string;
  onPickOrg: (id: string) => void;
  availableRoles: readonly AccessRole[];
  activeRoles: readonly string[];
  accountRolesCount: number;
  isRoleOverride: boolean;
  onAddRole: (roleName: string) => void;
  onRemoveRole: (roleName: string) => void;
  onResetRoles: () => void;
  onClearRoles: () => void;
  showDirect: boolean;
  onToggleDirect: () => void;
  directAccountId: string;
  onDirectAccountId: (value: string) => void;
  directOrgId: string;
  onDirectOrgId: (value: string) => void;
  customRolesInput: string;
  onCustomRolesInput: (value: string) => void;
}) {
  return (
    <Card title={t("accessCheck.section.subject")}>
      <div className={s.analyzerFields}>
        <KeyValue
          density="dense"
          items={[
            {
              key: "subject",
              label: t("accessCheck.selectedAccount"),
              value: selectedAccount ? (
                <PersonLabel person={selectedAccount} peers={accounts} linked={false} />
              ) : (
                <bdi>{subjectLabel}</bdi>
              ),
            },
          ]}
        />
        <SelectField
          label={t("accessCheck.pickAccount")}
          placeholder={accountsLoading && accounts.length === 0 ? t("common.loading") : t("accessCheck.pickAccount")}
          required={false}
          value={selectedAccount?.id ?? null}
          onChange={(id) => {
            const match = accounts.find((a) => a.id === id);
            if (match) onPickAccount(match);
          }}
          options={accounts.map((a) => ({
            id: a.id,
            label: personLabel(a, accounts).text,
          }))}
        />
        <div className={s.two}>
          <SelectField
            label={t("accessCheck.orgLabel")}
            placeholder={t("accessCheck.pickOrg")}
            required={false}
            value={effectiveOrg || null}
            onChange={onPickOrg}
            options={orgNodes.map(({ node }) => ({
              id: node.id,
              label: `${t(`access.scope.kind.${scopeKind(node.kind)}`)} · ${node.name}`,
            }))}
          />
          <SelectField
            label={t("accessCheck.rolesLabel")}
            placeholder={t("accessCheck.addRole")}
            required={false}
            value={null}
            onChange={onAddRole}
            options={availableRoles.map((r) => ({
              id: r.name_ko,
              label: r.name_ko,
            }))}
          />
        </div>
        <div className={s.analyzerRolesBar}>
          <div className={s.chips}>
            {activeRoles.length > 0 && (
              <TagGroup
                aria-label={t("accessCheck.rolesLabel")}
                items={activeRoles.map((roleName) => ({ id: roleName, label: roleName, tone: "info" as const }))}
                onRemove={onRemoveRole}
                removeLabel={(role) => t("accessCheck.removeRole", { role })}
              />
            )}
            {!isRoleOverride && accountRolesCount > 0 && (
              <small className={s.help}>{t("accessCheck.rolesFromAccount")}</small>
            )}
          </div>
          <div className={s.actions}>
            {isRoleOverride && (
              <Button size="sm" variant="ghost" onClick={onResetRoles}>
                {t("accessCheck.rolesUseAccount")}
              </Button>
            )}
            {activeRoles.length > 0 && (
              <Button size="sm" variant="ghost" onClick={onClearRoles}>
                {t("accessCheck.rolesClear")}
              </Button>
            )}
          </div>
        </div>
        <div>
          <Button size="sm" variant="ghost" aria-expanded={showDirect} onClick={onToggleDirect}>
            {showDirect ? <ChevronDown size={14} aria-hidden /> : <ChevronRight size={14} aria-hidden />}
            {t("accessCheck.directToggle")}
          </Button>
        </div>
        {showDirect && (
          <div className={s.two}>
            <Field label={t("accessCheck.directAccount")} required={false}>
              {(p) => <TextInput {...p} value={directAccountId} onChange={(e) => onDirectAccountId(e.target.value)} />}
            </Field>
            <Field label={t("accessCheck.directOrg")} required={false}>
              {(p) => <TextInput {...p} value={directOrgId} onChange={(e) => onDirectOrgId(e.target.value)} />}
            </Field>
            <Field label={t("accessCheck.directRoles")} required={false}>
              {(p) => <TextInput {...p} value={customRolesInput} onChange={(e) => onCustomRolesInput(e.target.value)} />}
            </Field>
          </div>
        )}
      </div>
    </Card>
  );
}

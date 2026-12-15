// SPDX-License-Identifier: LicenseRef-Proprietary
import type { UseQueryResult } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { codeText } from "../../../lib/labels";
import { personName } from "../../../reference/person/present";
import { buttonClass } from "../../../ui/button/button-class";
import { Card } from "../../../ui/card/card";
import { Chip } from "../../../ui/chip";
import { KeyValue } from "../../../ui/key-value/key-value";
import { Table } from "../../../ui/table";
import type { AccessEffective, AccessGrant, Account } from "../api";
import type { PolicyCatalogEntry, PolicyDraftRecord, PolicySimulationOutcome } from "../api/policy";
import { resolvePolicyLabel, summarizeEffectiveGrants, type EffectiveGrantSummary, type StandardAction } from "../domain/analyzer";
import type { OrgNode } from "../domain/scope";
import { domainText, enforcementText, levelText, scopeText, untilText } from "../present";
import s from "./access.module.css";

export type PointVerdict = {
  outcome: PolicySimulationOutcome;
  action: StandardAction;
  resourceType: string;
  resourceId: string;
  subjectLabel: string;
  orgLabel: string;
  roles: readonly string[];
  draftTitle?: string;
};

export type MatrixRow = {
  action: StandardAction;
  outcome: PolicySimulationOutcome;
};

function formatPolicies(
  ids: readonly string[] | undefined,
  catalog: readonly PolicyCatalogEntry[],
  drafts: readonly PolicyDraftRecord[],
): string {
  if (!ids?.length) return "—";
  return ids.map((id) => resolvePolicyLabel(id, catalog, drafts)).join(", ");
}

export function AccessCheckBreakdown({
  accountId,
  pointResult,
  bulkResults,
  policyCatalog,
  policyDrafts,
  effective,
  grants,
  accounts,
  domainOrder,
  roots,
  reasonCodes,
  showRbacBreakdown = true,
}: {
  accountId: string;
  pointResult: PointVerdict | null;
  bulkResults: readonly MatrixRow[];
  policyCatalog: readonly PolicyCatalogEntry[];
  policyDrafts: readonly PolicyDraftRecord[];
  effective: UseQueryResult<AccessEffective>;
  grants: readonly AccessGrant[];
  accounts: readonly Account[];
  domainOrder: readonly string[];
  roots: readonly OrgNode[];
  reasonCodes: readonly { code: string; label: string }[];
  showRbacBreakdown?: boolean;
}) {
  const provenanceText = (row: EffectiveGrantSummary) => {
    const grant = grants.find((g) => g.id === row.grant_id);
    const by = personName(accounts.find((a) => a.id === grant?.granted_by)?.display_name);
    const reason = reasonCodes.find((c) => c.code === grant?.reason_code)?.label ?? (grant?.reason_code ? codeText(`accessCodes.reason.${grant.reason_code}`, grant.reason_code) : "");
    return t("access.person.source", {
      role: row.role_name_ko,
      by,
      on: grant ? fmtDateTime(grant.granted_at) : "",
      until: untilText(row.valid_to),
      reason,
    });
  };

  return (
    <>
      {pointResult && (
        <Card title={t("accessCheck.resultTitle")}>
          <KeyValue
            items={[
              {
                key: "effect",
                label: t("accessCheck.resultTitle"),
                value: (
                  <Chip tone={pointResult.outcome.effect === "allow" ? "ok" : "danger"}>
                    {pointResult.outcome.effect === "allow" ? t("accessCheck.effect.allow") : t("accessCheck.effect.deny")}
                  </Chip>
                ),
              },
              {
                key: "mode",
                label: t("accessCheck.verdictMode"),
                value: pointResult.draftTitle
                  ? t("accessCheck.mode.draft", { title: pointResult.draftTitle })
                  : t("accessCheck.mode.live"),
              },
              { key: "subject", label: t("accessCheck.subjectLabel"), value: pointResult.subjectLabel },
              { key: "org", label: t("accessCheck.orgLabel"), value: pointResult.orgLabel },
              { key: "roles", label: t("accessCheck.rolesLabel"), value: pointResult.roles.join(", ") || "—" },
              {
                key: "target",
                label: t("accessCheck.section.target"),
                value: `${t(`accessCheck.action.${pointResult.action}`)} · ${pointResult.resourceType} / ${pointResult.resourceId}`,
              },
              {
                key: "policies",
                label: t("accessCheck.policies"),
                value: formatPolicies(pointResult.outcome.determining_policies, policyCatalog, policyDrafts),
              },
              ...(pointResult.outcome.reason
                ? [{ key: "reason", label: t("accessCheck.reason"), value: pointResult.outcome.reason }]
                : []),
              ...(pointResult.outcome.errors.length > 0
                ? [{ key: "errors", label: t("accessCheck.errors"), value: pointResult.outcome.errors.join(" · ") }]
                : []),
            ]}
          />
        </Card>
      )}

      {bulkResults.length > 0 && (
        <Card title={t("accessCheck.matrixTitle")} flush>
          <Table<MatrixRow>
            label={t("accessCheck.matrixTitle")}
            rows={[...bulkResults]}
            rowId={(r) => r.action}
            density="compact"
            columns={[
              { header: t("accessCheck.action"), card: "title", cell: (r) => t(`accessCheck.action.${r.action}`) },
              {
                header: t("accessCheck.resultTitle"),
                card: "status",
                fit: true,
                cell: (r) => (
                  <Chip tone={r.outcome.effect === "allow" ? "ok" : "danger"}>
                    {r.outcome.effect === "allow" ? t("accessCheck.effect.allow") : t("accessCheck.effect.deny")}
                  </Chip>
                ),
              },
              {
                header: t("accessCheck.policies"),
                card: "fact",
                cell: (r) => formatPolicies(r.outcome.determining_policies, policyCatalog, policyDrafts),
              },
            ]}
          />
        </Card>
      )}

      {showRbacBreakdown && accountId && (
        <Card
          title={t("accessCheck.rbacTitle")}
          tools={
            <Link to="/access/people/$accountId" params={{ accountId }} className={buttonClass("ghost", { size: "sm" })}>
              {t("accessCheck.rbacManage")}
            </Link>
          }
          flush
        >
          {effective.isPending ? (
            <div className={s.pad} role="status">{t("common.loading")}</div>
          ) : effective.error ? (
            <div className={s.pad} role="alert">{effective.error instanceof Error ? effective.error.message : t("accessCheck.errors")}</div>
          ) : effective.data?.is_ops ? (
            <div className={s.pad} role="status">{t("accessCheck.rbacOps")}</div>
          ) : (() => {
            const summaryRows = summarizeEffectiveGrants(effective.data?.entries ?? [], domainOrder);
            if (!summaryRows.length) {
              return (
                <div className={s.pad} role="status">
                  <strong>{t("accessCheck.rbacEmpty")}</strong>
                  <div className={s.help}>{t("accessCheck.rbacEmptyReason")}</div>
                </div>
              );
            }
            return (
              <Table<EffectiveGrantSummary>
                label={t("accessCheck.rbacTitle")}
                rows={summaryRows}
                rowId={(r) => r.key}
                density="compact"
                mobileLayout="compact"
                columns={[
                  {
                    header: t("accessCheck.rbacDomain"),
                    card: "title",
                    rowHeader: true,
                    cell: (r) => <strong>{domainText(r.domain)}</strong>,
                  },
                  {
                    header: t("accessCheck.rbacLevels"),
                    card: "fact",
                    cell: (r) => (
                      <div className={s.chips}>
                        {r.levels.map((l) => (
                          <Chip key={l} tone="info">{levelText(l)}</Chip>
                        ))}
                      </div>
                    ),
                  },
                  {
                    header: t("access.col.scope"),
                    card: "fact",
                    cell: (r) => (
                      <div className={s.chips}>
                        <bdi>{scopeText(roots, r.scope)}</bdi>
                        <Chip tone={r.enforcement === "ENFORCED" ? "ok" : r.enforcement === "PREPARED" ? "info" : "neutral"}>{enforcementText(r.enforcement)}</Chip>
                      </div>
                    ),
                  },
                  {
                    header: t("accessCheck.rbacProvenance"),
                    card: "fact",
                    cell: (r) => <small className={s.help}>{provenanceText(r)}</small>,
                  },
                  {
                    header: t("accessCheck.rbacCaveats"),
                    card: "omit",
                    cell: (r) =>
                      r.caveats.length > 0 ? (
                        <div className={s.chips}>
                          {r.caveats.map((c) => (
                            <Chip key={c} tone="warn">{codeText(`accessCodes.caveat.${c}`, c)}</Chip>
                          ))}
                        </div>
                      ) : (
                        <small className={s.help}>{t("accessCheck.rbacNoneCaveat")}</small>
                      ),
                  },
                ]}
              />
            );
          })()}
        </Card>
      )}
    </>
  );
}

// SPDX-License-Identifier: LicenseRef-Proprietary
import { useInfiniteQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { QueryState } from "../../../lib/react/query-state";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { EmptyState } from "../../../ui/empty-state";
import { KeyValue } from "../../../ui/key-value/key-value";
import { LongTable } from "../../../ui/long-table/long-table";
import { RecordSection } from "../../../ui/record/record-section";
import { SetupRail } from "../../../ui/setup-rail/setup-rail";
import { payrollRunsPages, type PayGroup, type PayrollRunsFilterParams } from "../api";
import { payDateRule, periodRule, runName, runStatus } from "../present";
import s from "./payroll-console.module.css";

const periodRange = (start: string, end: string) => `${fmtDate(start)} – ${fmtDate(end)}`;

type RunScopeFilters = Pick<PayrollRunsFilterParams, "workplace_id" | "attribution_month" | "sensitive_only">;

export function GroupRunsConsole({
  group,
  runFilters,
  hasRunFilters,
  onResetFilters,
}: {
  group: PayGroup;
  runFilters: RunScopeFilters;
  hasRunFilters: boolean;
  onResetFilters: () => void;
}) {
  const runs = useInfiniteQuery(
    payrollRunsPages({
      pay_group_id: group.id,
      legal_entity_id: group.legal_entity_id,
      workplace_id: runFilters.workplace_id,
      attribution_month: runFilters.attribution_month,
      sensitive_only: runFilters.sensitive_only,
    }),
  );
  const loadedRows = (runs.data?.pages ?? [])
    .flatMap(page => page.items)
    .filter(run => run.pay_group_id === group.id && run.legal_entity_id === group.legal_entity_id);
  const totalCount = runs.data ? (runs.data.pages[0]?.total ?? loadedRows.length) : undefined;
  return (
    <RecordSection
      id="payroll-group-runs"
      title={t("payroll.runs", { name: group.name })}
      tools={totalCount !== undefined ? <Chip>{t("statutory.count", { count: totalCount })}</Chip> : undefined}
    >
      <QueryState q={runs} layout="list">
        {data => {
          const rows = data.pages
            .flatMap(page => page.items)
            .filter(run => run.pay_group_id === group.id && run.legal_entity_id === group.legal_entity_id);
          const total = data.pages[0]?.total ?? rows.length;
          return rows.length ? (
            <div className={s.sectionStack}>
              <LongTable
                label={t("payroll.runs", { name: group.name })}
                empty={null}
                rows={rows}
                total={total}
                rowId={run => run.id}
                mobileLayout="compact"
                hasMore={Boolean(runs.hasNextPage)}
                loadingMore={runs.isFetchingNextPage}
                onLoadMore={() => void runs.fetchNextPage()}
                columns={[
                  {
                    id: "name",
                    header: t("payroll.runName"),
                    card: "title",
                    rowHeader: true,
                    cell: run => (
                      <Link to="/payroll/runs/$id" params={{ id: run.id }} search={{ workplace: runFilters.workplace_id }} className={s.plainLink}>
                        {runName(run, group)}
                      </Link>
                    ),
                  },
                  {
                    id: "period",
                    header: t("payroll.period"),
                    card: "fact",
                    cell: run => <bdi className="num">{periodRange(run.period_start, run.period_end)}</bdi>,
                  },
                  {
                    id: "payDate",
                    header: t("payroll.create.payDate"),
                    card: "fact",
                    cell: run => <bdi className="num">{fmtDate(run.pay_date)}</bdi>,
                  },
                  {
                    id: "status",
                    header: t("payroll.status"),
                    card: "status",
                    cell: run => <Chip>{runStatus(run.status)}</Chip>,
                  },
                ]}
              />
              {runs.hasNextPage ? (
                <div className={s.headActions}>
                  <Button size="sm" onClick={() => void runs.fetchNextPage()} disabled={runs.isFetchingNextPage}>
                    {t("common.more")}
                  </Button>
                </div>
              ) : null}
            </div>
          ) : hasRunFilters ? (
            <EmptyState
              title={t("payroll.noRuns")}
              reason={t("payroll.home.filter.emptyRunsReason")}
              actions={
                <Button size="sm" onClick={onResetFilters}>
                  {t("payroll.run.resetFilter")}
                </Button>
              }
            />
          ) : (
            <EmptyState title={t("payroll.noRuns")} reason={t("payroll.noRunsReason")} />
          );
        }}
      </QueryState>
    </RecordSection>
  );
}

export function PayrollGroupRulesSection({ group, entityName }: { group: PayGroup; entityName?: string }) {
  return (
    <RecordSection
      id="payroll-group-rules"
      title={group.name}
      tools={entityName ? <bdi className="muted">{entityName}</bdi> : undefined}
    >
      <KeyValue
        readOnly
        items={[
          { key: "payDateRule", label: t("payroll.payDateRule"), value: payDateRule(group.pay_date_rule) },
          { key: "basePeriod", label: t("payroll.basePeriod"), value: periodRule(group.base_period) },
          { key: "variablePeriod", label: t("payroll.variablePeriod"), value: periodRule(group.variable_period) },
          { key: "proration", label: t("payroll.proration"), value: t(`payroll.rule.${group.proration}`) },
          { key: "channel", label: t("payroll.channel"), value: t(`payroll.rule.${group.channel}`) },
          {
            key: "sensitive",
            label: t("payroll.sensitive"),
            value: t(
              group.sensitive === null
                ? "payroll.rule.unknown"
                : group.sensitive
                  ? "payroll.rule.sensitive.true"
                  : "payroll.rule.sensitive.false",
            ),
          },
          {
            key: "payBasisAllowed",
            label: t("payroll.payBasisAllowed"),
            value:
              group.pay_basis_allowed?.map(basis => t(`payroll.rule.${basis}`)).join(" · ") ??
              t("payroll.rule.unknown"),
          },
        ]}
      />
    </RecordSection>
  );
}

export function PayrollSetupEmptyState({ hasEntities, canSetup }: { hasEntities: boolean; canSetup: boolean }) {
  return (
    <div className={s.mainStack}>
      <SetupRail
        title={t("payroll.setup.title")}
        summary={t("payroll.setup.reason")}
        groups={[
          {
            key: "payroll",
            title: t("payroll.title"),
            steps: [
              {
                key: "entity",
                title: t("payroll.setup.entity"),
                state: hasEntities ? "done" : "todo",
                detail: t("payroll.setup.entityDetail"),
              },
              {
                key: "group",
                title: t("payroll.setup.group"),
                state: "todo",
                action: canSetup ? (
                  <Link to="/payroll/setup" className={buttonClass("primary", { size: "sm", className: s.nowrap })}>
                    {t("payroll.setup.add")}
                  </Link>
                ) : undefined,
                detail: t("payroll.setup.groupDetail"),
              },
              {
                key: "reference",
                title: t("payroll.setup.reference"),
                state: "todo",
                action: (
                  <Link
                    to="/payroll/reference"
                    search={{ entity: undefined }}
                    className={buttonClass("secondary", { size: "sm", className: s.nowrap })}
                  >
                    {t("payroll.reference.title")}
                  </Link>
                ),
                detail: t("payroll.setup.referenceDetail"),
              },
            ],
          },
        ]}
      />
    </div>
  );
}

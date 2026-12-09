// SPDX-License-Identifier: LicenseRef-Proprietary
import { useMemo, useState } from "react";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDate, fmtMonth } from "@console/i18n/format";
import { todayKst } from "../../../lib/pure/today";
import { QueryState } from "../../../lib/react/query-state";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { orgStructureRef } from "../../../reference/entity/api";
import { Button, ToggleButton } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { shiftMonth } from "../../../ui/date/days";
import { EmptyState } from "../../../ui/empty-state";
import { KeyValue } from "../../../ui/key-value/key-value";
import { LongTable } from "../../../ui/long-table/long-table";
import { ListRecord } from "../../../ui/patterns/list-record";
import { RecordSection } from "../../../ui/record/record-section";
import { SelectField, type SelectOption } from "../../../ui/select/select-field";
import { SetupRail } from "../../../ui/setup-rail/setup-rail";
import { payGroupsQuery, payrollRunsPages, type PayGroup, type PayrollRunsFilterParams } from "../api";
import { payDateRule, periodRule, runName, runStatus } from "../present";
import s from "./payroll-console.module.css";

const ALL_KEY = "__all__";
const MONTH_FILTER_SPAN = 18;
const periodRange = (start: string, end: string) => `${fmtDate(start)} – ${fmtDate(end)}`;

type RunScopeFilters = Pick<PayrollRunsFilterParams, "workplace_id" | "attribution_month" | "sensitive_only">;

function GroupRunsConsole({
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
                      <Link to="/payroll/runs/$id" params={{ id: run.id }} className={s.plainLink}>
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

export function PayrollHomeConsole({
  setupAccess,
  createAccess,
}: {
  setupAccess: unknown;
  createAccess: unknown;
}) {
  const groups = useQuery(payGroupsQuery);
  const structure = useQuery({ ...orgStructureRef, retry: false });
  const access = useQuery(myAccessQuery);
  const navigate = useNavigate();
  const [selectedGroupId, setSelectedGroupId] = useState<string | null>(null);
  const [selectedEntityId, setSelectedEntityId] = useState<string | undefined>(undefined);
  const [selectedWorkplaceId, setSelectedWorkplaceId] = useState<string | undefined>(undefined);
  const [selectedMonth, setSelectedMonth] = useState<string | undefined>(undefined);
  const [sensitiveOnly, setSensitiveOnly] = useState(false);

  const canSetup = Boolean(
    access.data &&
      setupAccess &&
      (setupAccess === "signed-in" || accessRefusal(access.data, setupAccess as never) === null),
  );
  const canCreate = Boolean(
    access.data &&
      createAccess &&
      (createAccess === "signed-in" || accessRefusal(access.data, createAccess as never) === null),
  );

  const items = groups.data?.items ?? [];
  const entities = groups.data?.legal_entities ?? [];
  const hasSensitiveGroups = items.some(group => group.sensitive === true);
  const effectiveSensitiveOnly = hasSensitiveGroups && sensitiveOnly;

  const allWorkplaces = useMemo(
    () =>
      (structure.data?.entities ?? []).flatMap(entityNode =>
        (entityNode.children ?? [])
          .filter(child => child.kind === "WORKPLACE")
          .map(wp => ({
            id: wp.id,
            name: wp.name,
            entityId: entityNode.id,
            entityName: entityNode.name,
          })),
      ),
    [structure.data],
  );
  const visibleWorkplaces = useMemo(
    () => (selectedEntityId ? allWorkplaces.filter(wp => wp.entityId === selectedEntityId) : allWorkplaces),
    [allWorkplaces, selectedEntityId],
  );
  const effectiveWorkplaceId =
    selectedWorkplaceId && visibleWorkplaces.some(wp => wp.id === selectedWorkplaceId)
      ? selectedWorkplaceId
      : undefined;

  const entityOptions = useMemo<SelectOption[]>(
    () => [
      { id: ALL_KEY, label: t("payroll.home.filter.allEntities") },
      ...entities.map(entity => ({
        id: entity.id,
        label: entity.name ?? t("payroll.entityUnnamed"),
      })),
    ],
    [entities],
  );
  const workplaceOptions = useMemo<SelectOption[]>(
    () => [
      { id: ALL_KEY, label: t("payroll.home.filter.allWorkplaces") },
      ...visibleWorkplaces.map(wp => ({
        id: wp.id,
        label: !selectedEntityId && entities.length > 1 ? `${wp.name} · ${wp.entityName}` : wp.name,
      })),
    ],
    [visibleWorkplaces, selectedEntityId, entities.length],
  );
  const monthOptions = useMemo<SelectOption[]>(() => {
    const current = todayKst().slice(0, 7);
    const months = Array.from({ length: MONTH_FILTER_SPAN }, (_, idx) => shiftMonth(current, 1 - idx));
    return [
      { id: ALL_KEY, label: t("payroll.home.filter.allMonths") },
      ...months.map(month => ({ id: month, label: fmtMonth(month) })),
    ];
  }, []);

  const filteredItems = useMemo(
    () =>
      items.filter(
        group =>
          (!selectedEntityId || group.legal_entity_id === selectedEntityId) &&
          (!effectiveSensitiveOnly || group.sensitive === true),
      ),
    [items, selectedEntityId, effectiveSensitiveOnly],
  );
  const activeGroup = filteredItems.find(g => g.id === selectedGroupId) ?? filteredItems[0];
  const entityName = activeGroup
    ? entities.find(entity => entity.id === activeGroup.legal_entity_id)?.name ?? t("payroll.entityUnnamed")
    : undefined;

  const hasActiveFilters = Boolean(selectedEntityId || effectiveWorkplaceId || selectedMonth || effectiveSensitiveOnly);
  const hasRunFilters = Boolean(effectiveWorkplaceId || selectedMonth || effectiveSensitiveOnly);
  const resetFilters = () => {
    setSelectedEntityId(undefined);
    setSelectedWorkplaceId(undefined);
    setSelectedMonth(undefined);
    setSensitiveOnly(false);
  };

  const primaryAction = canCreate
    ? { id: "payroll-create-run", label: t("payroll.create.title"), onAction: () => void navigate({ to: "/payroll/runs/new" }) }
    : canSetup
      ? { id: "payroll-setup", label: t("payroll.setup.add"), onAction: () => void navigate({ to: "/payroll/setup" }) }
      : undefined;

  const filterToolbar =
    items.length > 0 ? (
      <div className={s.filterRow}>
        {entities.length > 0 ? (
          <div className={s.filterControl}>
            <SelectField
              label={t("payroll.entity")}
              hideLabel
              required={false}
              options={entityOptions}
              value={selectedEntityId ?? ALL_KEY}
              onChange={next => {
                const nextEntity = next === ALL_KEY ? undefined : next;
                setSelectedEntityId(nextEntity);
                if (
                  nextEntity &&
                  selectedWorkplaceId &&
                  !allWorkplaces.some(w => w.id === selectedWorkplaceId && w.entityId === nextEntity)
                ) {
                  setSelectedWorkplaceId(undefined);
                }
              }}
              placeholder={t("payroll.home.filter.allEntities")}
            />
          </div>
        ) : null}
        {allWorkplaces.length > 0 ? (
          <div className={s.filterControl}>
            <SelectField
              label={t("payroll.home.filter.workplace")}
              hideLabel
              required={false}
              options={workplaceOptions}
              value={effectiveWorkplaceId ?? ALL_KEY}
              onChange={next => setSelectedWorkplaceId(next === ALL_KEY ? undefined : next)}
              placeholder={t("payroll.home.filter.allWorkplaces")}
            />
          </div>
        ) : null}
        <div className={s.filterControl}>
          <SelectField
            label={t("payroll.create.month")}
            hideLabel
            required={false}
            options={monthOptions}
            value={selectedMonth ?? ALL_KEY}
            onChange={next => setSelectedMonth(next === ALL_KEY ? undefined : next)}
            placeholder={t("payroll.home.filter.allMonths")}
          />
        </div>
        {hasSensitiveGroups ? (
          <ToggleButton
            size="sm"
            look="chip"
            pressed={effectiveSensitiveOnly}
            onClick={() => setSensitiveOnly(prev => !prev)}
            className={s.nowrap}
          >
            {t("payroll.home.filter.sensitiveOnly")}
          </ToggleButton>
        ) : null}
        {hasActiveFilters ? (
          <Button size="sm" variant="ghost" className={s.nowrap} onClick={resetFilters}>
            {t("payroll.run.resetFilter")}
          </Button>
        ) : null}
      </div>
    ) : undefined;

  const rail =
    filteredItems.length > 0 && activeGroup ? (
      <nav aria-label={t("payroll.home.groups")} className={s.railList}>
        {filteredItems.map(group => {
          const groupEntity = entities.find(e => e.id === group.legal_entity_id)?.name;
          const active = group.id === activeGroup.id;
          return (
            <Button
              key={group.id}
              size="sm"
              variant={active ? "primary" : "ghost"}
              aria-pressed={active}
              className={s.railItem}
              onClick={() => setSelectedGroupId(group.id)}
            >
              {groupEntity ? `${group.name} · ${groupEntity}` : group.name}
            </Button>
          );
        })}
      </nav>
    ) : undefined;

  const mainContent =
    filteredItems.length > 0 && activeGroup ? (
      <div className={s.mainStack}>
        <RecordSection
          id="payroll-group-rules"
          title={activeGroup.name}
          tools={entityName ? <bdi className="muted">{entityName}</bdi> : undefined}
        >
          <KeyValue
            readOnly
            items={[
              { key: "payDateRule", label: t("payroll.payDateRule"), value: payDateRule(activeGroup.pay_date_rule) },
              { key: "basePeriod", label: t("payroll.basePeriod"), value: periodRule(activeGroup.base_period) },
              { key: "variablePeriod", label: t("payroll.variablePeriod"), value: periodRule(activeGroup.variable_period) },
              { key: "proration", label: t("payroll.proration"), value: t(`payroll.rule.${activeGroup.proration}`) },
              { key: "channel", label: t("payroll.channel"), value: t(`payroll.rule.${activeGroup.channel}`) },
              {
                key: "sensitive",
                label: t("payroll.sensitive"),
                value: t(
                  activeGroup.sensitive === null
                    ? "payroll.rule.unknown"
                    : activeGroup.sensitive
                      ? "payroll.rule.sensitive.true"
                      : "payroll.rule.sensitive.false",
                ),
              },
              {
                key: "payBasisAllowed",
                label: t("payroll.payBasisAllowed"),
                value:
                  activeGroup.pay_basis_allowed?.map(basis => t(`payroll.rule.${basis}`)).join(" · ") ??
                  t("payroll.rule.unknown"),
              },
            ]}
          />
        </RecordSection>
        <GroupRunsConsole
          group={activeGroup}
          runFilters={{
            workplace_id: effectiveWorkplaceId,
            attribution_month: selectedMonth,
            sensitive_only: effectiveSensitiveOnly || undefined,
          }}
          hasRunFilters={hasRunFilters}
          onResetFilters={resetFilters}
        />
      </div>
    ) : items.length > 0 ? (
      <EmptyState
        title={t("payroll.home.filter.emptyTitle")}
        reason={t("payroll.home.filter.emptyReason")}
        actions={
          <Button size="sm" onClick={resetFilters}>
            {t("payroll.run.resetFilter")}
          </Button>
        }
      />
    ) : groups.data ? (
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
                  state: entities.length ? "done" : "todo",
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
    ) : null;

  return (
    <ListRecord
      q={groups}
      filters={filterToolbar}
      head={{
        title: t("payroll.title"),
        titleId: "payroll-home-title",
        primary: primaryAction,
        actions: (
          <div className={s.headActions}>
            {canCreate && canSetup ? (
              <Link to="/payroll/setup" className={buttonClass("secondary", { size: "sm", className: s.nowrap })}>
                {t("payroll.setup.add")}
              </Link>
            ) : null}
            <Link
              to="/payroll/reference"
              search={{ entity: undefined }}
              className={buttonClass("secondary", { size: "sm", className: s.nowrap })}
            >
              {t("payroll.reference.title")}
            </Link>
          </div>
        ),
      }}
      rail={rail}
      list={mainContent}
      statusSegments={
        groups.data
          ? [
              { id: "count", content: t("payroll.home.statusGroups", { count: filteredItems.length }) },
              ...(activeGroup ? [{ id: "active", tone: "strong" as const, content: activeGroup.name }] : []),
            ]
          : undefined
      }
    />
  );
}

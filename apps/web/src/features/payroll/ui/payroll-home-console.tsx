// SPDX-License-Identifier: LicenseRef-Proprietary
import { useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtMonth } from "@console/i18n/format";
import { todayKst } from "../../../lib/pure/today";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { orgStructureRef } from "../../../reference/entity/api";
import { Button, ToggleButton } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { shiftMonth } from "../../../ui/date/days";
import { EmptyState } from "../../../ui/empty-state";
import { ListRecord } from "../../../ui/patterns/list-record";
import { SelectField, type SelectOption } from "../../../ui/select/select-field";
import { payGroupsQuery } from "../api";
import { GroupRunsConsole, PayrollGroupRulesSection, PayrollSetupEmptyState } from "./payroll-home-sections";
import s from "./payroll-console.module.css";

const ALL_KEY = "__all__";
const MONTH_FILTER_SPAN = 18;
const EMPTY_ITEMS: readonly never[] = [];

/** The payroll home's filters, as the `/payroll` URL carries them. */
export type PayrollHomeFilters = { entity?: string; workplace?: string; month?: string; sensitive?: true };

export function PayrollHomeConsole({
  setupAccess,
  createAccess,
  filters: urlFilters,
  onFiltersChange,
}: {
  setupAccess: unknown;
  createAccess: unknown;
  filters: PayrollHomeFilters;
  onFiltersChange: (next: PayrollHomeFilters) => void;
}) {
  const groups = useQuery(payGroupsQuery);
  const structure = useQuery({ ...orgStructureRef, retry: false });
  const access = useQuery(myAccessQuery);
  const navigate = useNavigate();
  const [selectedGroupId, setSelectedGroupId] = useState<string | null>(null);
  // The filter bar is not on an approved board: it ships dark, and until released a filtered link narrows nothing.
  const filtersReleased = useReleaseToggle("payroll-home-filters");
  const filters = filtersReleased ? urlFilters : {};
  const { entity: selectedEntityId, workplace: selectedWorkplaceId, month: selectedMonth } = filters;
  const sensitiveOnly = filters.sensitive === true;
  const setFilter = (next: PayrollHomeFilters) => onFiltersChange({ ...filters, ...next });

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

  const items = groups.data?.items ?? EMPTY_ITEMS;
  const entities = groups.data?.legal_entities ?? EMPTY_ITEMS;
  const hasSensitiveGroups = items.some(group => group.sensitive === true);
  const effectiveSensitiveOnly = hasSensitiveGroups && sensitiveOnly;

  const allWorkplaces = useMemo(
    () =>
      (structure.data?.entities ?? []).flatMap(entityNode =>
        (entityNode.children ?? [])
          .filter(child => child.kind === "WORKPLACE")
          .map(wp => ({ id: wp.id, name: wp.name, entityId: entityNode.id, entityName: entityNode.name })),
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
      ...entities.map(entity => ({ id: entity.id, label: entity.name ?? t("payroll.entityUnnamed") })),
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
  const resetFilters = () => onFiltersChange({});

  const primaryAction = canCreate
    ? { id: "payroll-create-run", label: t("payroll.create.title"), onAction: () => void navigate({ to: "/payroll/runs/new" }) }
    : canSetup
      ? { id: "payroll-setup", label: t("payroll.setup.add"), onAction: () => void navigate({ to: "/payroll/setup" }) }
      : undefined;

  const filterToolbar =
    filtersReleased && items.length > 0 ? (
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
                // A workplace of another entity than the one chosen is dropped.
                const keepsWorkplace = !nextEntity || allWorkplaces.some(w => w.id === selectedWorkplaceId && w.entityId === nextEntity);
                setFilter({ entity: nextEntity, workplace: keepsWorkplace ? selectedWorkplaceId : undefined });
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
              onChange={next => setFilter({ workplace: next === ALL_KEY ? undefined : next })}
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
            onChange={next => setFilter({ month: next === ALL_KEY ? undefined : next })}
            placeholder={t("payroll.home.filter.allMonths")}
          />
        </div>
        {hasSensitiveGroups ? (
          <ToggleButton
            size="sm"
            look="chip"
            pressed={effectiveSensitiveOnly}
            onClick={() => setFilter({ sensitive: effectiveSensitiveOnly ? undefined : true })}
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
        <PayrollGroupRulesSection group={activeGroup} entityName={entityName} />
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
      <PayrollSetupEmptyState hasEntities={entities.length > 0} canSetup={canSetup} />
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

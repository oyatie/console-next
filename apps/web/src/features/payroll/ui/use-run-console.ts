// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtMonth } from "@console/i18n/format";
import { SEARCH_DEBOUNCE_MS } from "../../../lib/freshness";
import { queryView, readGroup } from "../../../lib/react/query-view";
import { orgStructureRef } from "../../../reference/entity/api";
import { findPayrollRunForScopeQuery, payGroupsQuery, payrollRatesQuery, payrollRunQuery } from "../api";
import {
  buildPayGroupOptions,
  resolveAttentionSummary,
  resolveLineSelection,
  resolveRunPagination,
  resolveRunScopeState,
  resolveVisibleRegisterLines,
  type RunScopeState,
} from "../domain/run-console-scope";
import { isLineAttention, type RegisterFilterMode } from "../domain/run-register";
import type { RunLifecycleSheetKind } from "../domain/run-lifecycle";
import type { RunSideTab } from "./run-lifecycle-pane";

const RUN_PAGE_LIMIT = 50;

/**
 * `lineScope`, where the register filters are released: the workplace the register is narrowed to, kept in the URL by
 * the caller. Without it the register reads and counts the whole run.
 */
export function useRunConsole(
  id: string,
  onSelectRun?: (runId: string) => void,
  lineScope?: { workplaceId?: string; setWorkplaceId: (next: string | undefined) => void },
) {
  const [prevId, setPrevId] = useState(id);
  // A run belongs to one legal entity, latched once read: its register narrows only to that entity's workplaces.
  const [runEntity, setRunEntity] = useState<{ runId: string; entityId: string | null }>();
  const structure = useQuery({ ...orgStructureRef, retry: false, enabled: Boolean(lineScope) });
  const workplacesOf = (entityId: string | null | undefined) =>
    (structure.data?.entities.find(node => node.id === entityId)?.children ?? [])
      .filter(child => child.kind === "WORKPLACE")
      .map(wp => ({ id: wp.id, name: wp.name }));
  // The URL's workplace narrows while the run's workplaces are unknown; once known (or unreadable), only if it is one of them.
  const workplacesKnown = structure.isError || (runEntity?.runId === id && structure.data !== undefined);
  const urlWorkplace = lineScope?.workplaceId;
  const lineWorkplace =
    urlWorkplace && (!workplacesKnown || workplacesOf(runEntity?.entityId).some(wp => wp.id === urlWorkplace)) ? urlWorkplace : undefined;
  const [prevWorkplace, setPrevWorkplace] = useState(lineWorkplace);
  const [offset, setOffset] = useState(0);
  const [filter, setFilter] = useState<RegisterFilterMode>("all");
  const [findQuery, setFindQuery] = useState("");
  const [debouncedQ, setDebouncedQ] = useState("");
  const [composing, setComposing] = useState(false);
  const [selectedId, setSelectedId] = useState<string>();
  const [checkedIds, setCheckedIds] = useState<Set<string>>(() => new Set());
  const [showPreview, setShowPreview] = useState(true);
  const [periodOverride, setPeriodOverrideState] = useState<string>();
  const [groupOverride, setGroupOverrideState] = useState<string>();
  const [exportOpen, setExportOpenState] = useState(false);
  const [retroOpen, setRetroOpenState] = useState(false);
  const [lifecycleSheet, setLifecycleSheetState] = useState<RunLifecycleSheetKind | null>(null);
  const [sideTab, setSideTabState] = useState<RunSideTab | null>(null);
  const [latchedHeadcount, setLatchedHeadcount] = useState<{ runId: string; total: number } | null>(null);
  const [bankOnlyKnown, setBankOnlyKnown] = useState(false);
  const [fullRunLoaded, setFullRunLoaded] = useState(false);

  if (prevId !== id) {
    setPrevId(id);
    setOffset(0);
    setFilter("all");
    setFindQuery("");
    setDebouncedQ("");
    setSelectedId(undefined);
    setCheckedIds(new Set());
    setPeriodOverrideState(undefined);
    setGroupOverrideState(undefined);
    setExportOpenState(false);
    setRetroOpenState(false);
    setLifecycleSheetState(null);
    setSideTabState(null);
    setLatchedHeadcount(null);
    setBankOnlyKnown(false);
    setFullRunLoaded(false);
  }
  if (prevWorkplace !== lineWorkplace) {
    setPrevWorkplace(lineWorkplace);
    setOffset(0);
  }

  useEffect(() => {
    if (composing) return;
    const trimmed = findQuery.trim();
    if (!trimmed || trimmed === debouncedQ) return;
    const timer = setTimeout(() => {
      setDebouncedQ(trimmed);
      setOffset(0);
    }, SEARCH_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  }, [findQuery, composing, debouncedQ]);

  const missingBankOnly = filter === "attention" && !fullRunLoaded && bankOnlyKnown;
  const attentionOnly = filter === "attention" && !fullRunLoaded && !bankOnlyKnown;
  const serverQ = debouncedQ || undefined;
  const queryParams =
    offset > 0 || missingBankOnly || attentionOnly || serverQ || lineWorkplace
      ? {
          limit: RUN_PAGE_LIMIT,
          ...(offset > 0 ? { offset } : {}),
          ...(missingBankOnly ? { missing_bank_only: true } : {}),
          ...(attentionOnly ? { attention_only: true } : {}),
          ...(serverQ ? { q: serverQ } : {}),
          ...(lineWorkplace ? { workplace_id: lineWorkplace } : {}),
        }
      : undefined;

  const detail = useQuery({
    ...payrollRunQuery(id, queryParams),
    placeholderData: prev => (prev?.run.id === id ? prev : undefined),
  });
  const groups = useQuery(payGroupsQuery);
  const routeDetail = detail.data?.run.id === id ? detail.data : undefined;
  const routeRun = routeDetail?.run;
  if (routeRun && runEntity?.runId !== id) setRunEntity({ runId: id, entityId: routeRun.legal_entity_id });
  const runWorkplaces = workplacesOf(routeRun?.legal_entity_id);
  // A narrowed read counts only the workplace's lines: before calculation the run's own headcount is one unnarrowed line away.
  const headRead = Boolean(lineWorkplace) && Boolean(routeDetail) && !routeDetail?.calculation && latchedHeadcount?.runId !== id;
  const head = useQuery({ ...payrollRunQuery(id, { limit: 1 }), enabled: headRead });
  const q = readGroup(headRead ? [detail, groups, head] : [detail, groups]);
  const view = queryView(q);
  const entities = groups.data?.legal_entities ?? [];
  const payGroupOptions = buildPayGroupOptions(groups.data?.items ?? [], entities, routeRun?.legal_entity_id);

  const activePeriod = periodOverride ?? routeRun?.attribution_month ?? "2026-10";
  const defaultGroupKey = routeRun ? `${routeRun.legal_entity_id}:${routeRun.pay_group_id}` : (payGroupOptions[0]?.value ?? "");
  const activeGroupKey = groupOverride ?? defaultGroupKey;
  const selectedGroup = payGroupOptions.find(option => option.value === activeGroupKey);
  const activeEntityId = selectedGroup?.entityId ?? routeRun?.legal_entity_id ?? "";
  const entityLabel = entities.find(entity => entity.id === activeEntityId)?.name ?? t("payroll.entityUnnamed");
  // A group id is unique only within its legal entity: never name another entity's group.
  const groupLabel =
    routeRun && groups.data ? (selectedGroup?.label ?? `${t("payroll.group")} · ${t("payroll.rule.unknown")}`) : undefined;
  const qualifiedGroupLabel =
    groupLabel && entityLabel && !groupLabel.startsWith(`${entityLabel} · `) ? `${entityLabel} · ${groupLabel}` : groupLabel;
  const groupPeriodLabel = qualifiedGroupLabel
    ? `${qualifiedGroupLabel} · ${fmtMonth(activePeriod)}`
    : routeDetail
      ? fmtMonth(activePeriod)
      : undefined;

  const scopeMismatch = Boolean(
    routeRun &&
      ((periodOverride && periodOverride !== routeRun.attribution_month) ||
        (groupOverride && groupOverride !== defaultGroupKey)),
  );
  const targetGroupId = selectedGroup?.groupId ?? routeRun?.pay_group_id ?? "";
  const scopeLookupEnabled = Boolean(scopeMismatch && activeEntityId && targetGroupId && activePeriod);
  const matchingRun = useQuery({
    ...findPayrollRunForScopeQuery({
      entityId: activeEntityId,
      groupId: targetGroupId,
      period: activePeriod,
      kind: routeRun?.kind,
    }),
    enabled: scopeLookupEnabled,
  });
  const matchedRun = scopeMismatch ? (matchingRun.data ?? undefined) : undefined;
  const scopeState: RunScopeState = resolveRunScopeState({
    scopeMismatch,
    lookupEnabled: scopeLookupEnabled,
    lookupPending: matchingRun.isPending,
    lookupFetching: matchingRun.isFetching,
    matchedRunId: matchedRun?.id,
    currentRunId: id,
  });

  useEffect(() => {
    if (matchedRun && matchedRun.id !== id && onSelectRun) onSelectRun(matchedRun.id);
  }, [matchedRun, id, onSelectRun]);

  const effectiveDetail = scopeMismatch ? undefined : routeDetail;
  const effectiveRun = scopeMismatch ? undefined : routeRun;
  const lines = effectiveDetail?.lines ?? [];
  const rates = useQuery({
    ...payrollRatesQuery(effectiveRun?.legal_entity_id ?? ""),
    enabled: Boolean(effectiveRun?.legal_entity_id && lines.length > 0),
  });

  const attentionSummary = resolveAttentionSummary({
    detail: effectiveDetail,
    attentionOnPage: lines.filter(isLineAttention).length,
    bankOnlyKnown,
    isPlaceholderData: detail.isPlaceholderData,
    scopeMismatch,
    narrowed: Boolean(lineWorkplace),
  });
  if (effectiveDetail && !detail.isPlaceholderData && attentionSummary.serverBankOnly !== bankOnlyKnown) {
    setBankOnlyKnown(attentionSummary.serverBankOnly);
  }

  const isFilteredQuery = missingBankOnly || attentionOnly || Boolean(serverQ || lineWorkplace);
  if (!isFilteredQuery && effectiveDetail && !detail.isPlaceholderData) {
    if (latchedHeadcount?.runId !== effectiveDetail.run.id || latchedHeadcount.total !== effectiveDetail.lines_total) {
      setLatchedHeadcount({ runId: effectiveDetail.run.id, total: effectiveDetail.lines_total });
    }
    const completePage = effectiveDetail.lines_offset === 0 && effectiveDetail.lines.length >= effectiveDetail.lines_total;
    if (completePage !== fullRunLoaded) setFullRunLoaded(completePage);
  }
  const runHeadcount =
    scopeMismatch || !effectiveDetail
      ? 0
      : effectiveDetail.calculation
        ? effectiveDetail.calculation.calculated_lines + effectiveDetail.calculation.blocked_lines
        : latchedHeadcount && latchedHeadcount.runId === effectiveDetail.run.id
          ? latchedHeadcount.total
          : lineWorkplace
            ? (head.data?.lines_total ?? 0)
            : effectiveDetail.lines_total;

  const { hasBankIssues, attentionCount, missingBankCount, blockedLinesCount } = attentionSummary;
  const unreviewed = effectiveDetail?.calculation ? !effectiveDetail.calculation.payable : false;
  const attendanceOpenWarning = Boolean(
    effectiveRun && (effectiveRun.status === "STAGED" || effectiveRun.status === "BLOCKED_LEGAL_GATE"),
  );

  const awaitingServerFilter = composing || findQuery.trim() !== debouncedQ || detail.isPlaceholderData;
  const serverAttentionApplied = Boolean(
    effectiveDetail &&
      attentionOnly &&
      !detail.isPlaceholderData &&
      (effectiveDetail.lines_total < runHeadcount ||
        (effectiveDetail.exceptions_open > 0 &&
          lines.length <= effectiveDetail.exceptions_open + blockedLinesCount + missingBankCount)),
  );
  const visibleLines = resolveVisibleRegisterLines({
    scopeMismatch,
    lines,
    filter,
    findQuery,
    awaitingServerFilter,
    serverAttentionApplied,
  });
  const selection = resolveLineSelection(visibleLines, selectedId, checkedIds);
  const pagination = resolveRunPagination({ detail: effectiveDetail, visibleCount: visibleLines.length, defaultLimit: RUN_PAGE_LIMIT });
  const readyCount = Math.max(0, runHeadcount - attentionCount);
  const dataReady =
    !scopeMismatch &&
    Boolean(effectiveDetail && effectiveRun) &&
    !q.isPending &&
    !q.error &&
    (view === "ready" || view === "stale" || view === "offline");

  const closeInteractiveOverlays = () => {
    setExportOpenState(false);
    setRetroOpenState(false);
    setLifecycleSheetState(null);
    setSideTabState(null);
  };
  const setPeriodOverride = (next: string | undefined) => {
    closeInteractiveOverlays();
    setPeriodOverrideState(next);
  };
  const setGroupOverride = (next: string | undefined) => {
    closeInteractiveOverlays();
    setGroupOverrideState(next);
  };
  const resetScope = () => {
    closeInteractiveOverlays();
    setPeriodOverrideState(undefined);
    setGroupOverrideState(undefined);
  };
  const setExportOpen = (next: boolean) => setExportOpenState(next && Boolean(effectiveRun));
  const setRetroOpen = (next: boolean) => setRetroOpenState(next && Boolean(effectiveRun));
  const setLifecycleSheet = (next: RunLifecycleSheetKind | null) => setLifecycleSheetState(effectiveRun ? next : null);
  const setSideTab = (next: RunSideTab | null | ((prev: RunSideTab | null) => RunSideTab | null)) => {
    if (!effectiveRun) {
      setSideTabState(null);
      return;
    }
    setSideTabState(next);
  };
  const handleFilterChange = (next: RegisterFilterMode) => {
    setFilter(next);
    setOffset(0);
  };
  const handleFindChange = (next: string) => {
    setFindQuery(next);
    if (!next.trim()) {
      setDebouncedQ("");
      setOffset(0);
    }
  };
  const resetFilters = () => {
    setFilter("all");
    setFindQuery("");
    setDebouncedQ("");
    lineScope?.setWorkplaceId(undefined);
    setOffset(0);
  };

  return {
    q, routeDetail, routeRun, effectiveDetail, effectiveRun, payGroupOptions, activePeriod, activeGroupKey,
    entityLabel, groupLabel, groupPeriodLabel, lines, ratesData: rates.data, filter, findQuery, debouncedQ,
    setComposing, showPreview, setShowPreview, setOffset, setSelectedId, checkedIds, setCheckedIds,
    exportOpen: Boolean(effectiveDetail && effectiveRun && exportOpen), setExportOpen,
    retroOpen: Boolean(effectiveDetail && effectiveRun && retroOpen), setRetroOpen,
    lifecycleSheet: effectiveDetail && effectiveRun ? lifecycleSheet : null, setLifecycleSheet,
    sideTab: effectiveDetail && effectiveRun ? sideTab : null, setSideTab,
    setPeriodOverride, setGroupOverride, resetScope, hasBankIssues, runHeadcount, attentionCount,
    unreviewed, attendanceOpenWarning, scopeMismatch, scopeState, visibleLines, ...selection,
    pagination, readyCount, dataReady, isPlaceholderData: detail.isPlaceholderData,
    handleFilterChange, handleFindChange, resetFilters,
    // Narrowed, the server still counts and totals the whole run: every such figure is labelled whole-run.
    wholeRun: Boolean(lineWorkplace),
    lineFilters: lineScope ? { workplace: lineWorkplace, setWorkplace: lineScope.setWorkplaceId, workplaces: runWorkplaces } : undefined,
  };
}

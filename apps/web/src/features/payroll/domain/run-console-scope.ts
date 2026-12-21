// SPDX-License-Identifier: LicenseRef-Proprietary
import {
  filterRegisterLines,
  type PayrollLineSummary,
  type PayrollRunDetail,
  type RegisterFilterMode,
} from "./run-register";

export type RunScopeState = "matched" | "resolving" | "missing";

type PayGroupOption = {
  value: string;
  entityId: string;
  groupId: string;
  name: string;
  label: string;
};

export function buildPayGroupOptions(
  rawGroups: readonly { id: string; legal_entity_id: string; name: string }[],
  entities: readonly { id: string; name: string | null }[],
  runEntityId?: string | null,
): PayGroupOption[] {
  const scoped = runEntityId ? rawGroups.filter(item => item.legal_entity_id === runEntityId) : rawGroups;
  const nameCounts = new Map<string, number>();
  for (const item of scoped) nameCounts.set(item.name, (nameCounts.get(item.name) ?? 0) + 1);
  return scoped.map(item => {
    const entity = entities.find(e => e.id === item.legal_entity_id);
    const duplicate = (nameCounts.get(item.name) ?? 0) > 1;
    const label = duplicate && entity?.name ? `${entity.name} · ${item.name}` : item.name;
    return {
      value: `${item.legal_entity_id}:${item.id}`,
      entityId: item.legal_entity_id,
      groupId: item.id,
      name: item.name,
      label,
    };
  });
}

export function resolveLineSelection(
  visibleLines: readonly PayrollLineSummary[],
  selectedId: string | undefined,
  checkedIds: ReadonlySet<string>,
) {
  const activeLine = visibleLines.find(line => line.id === selectedId) ?? visibleLines[0];
  const checkedOnPage = visibleLines.filter(line => checkedIds.has(line.id));
  const selectedStatusLine =
    checkedOnPage.length > 0 ? (checkedOnPage.find(line => line.id === activeLine?.id) ?? checkedOnPage[0]) : activeLine;
  const selectedStatusCount = checkedOnPage.length > 0 ? checkedOnPage.length : activeLine ? 1 : 0;
  const selectedStatusName = selectedStatusLine
    ? selectedStatusLine.employee_number
      ? `${selectedStatusLine.employee_display_name} ${selectedStatusLine.employee_number}`
      : selectedStatusLine.employee_display_name
    : "";
  return { activeLine, checkedOnPage, selectedStatusLine, selectedStatusCount, selectedStatusName };
}

type RunPaginationState = {
  pageLimit: number;
  rangeFrom: number;
  rangeTo: number;
  hasPrevPage: boolean;
  hasNextPage: boolean;
  prevOffset: number;
  prevCount: number;
  nextOffset: number;
  nextCount: number;
  showBar: boolean;
};

export function resolveRunScopeState(input: {
  scopeMismatch: boolean;
  lookupEnabled: boolean;
  lookupPending: boolean;
  lookupFetching: boolean;
  matchedRunId?: string;
  currentRunId: string;
}): RunScopeState {
  if (!input.scopeMismatch) return "matched";
  if (
    (input.lookupEnabled && (input.lookupPending || input.lookupFetching)) ||
    Boolean(input.matchedRunId && input.matchedRunId !== input.currentRunId)
  ) {
    return "resolving";
  }
  return "missing";
}

export function resolveAttentionSummary(input: {
  detail?: PayrollRunDetail;
  attentionOnPage: number;
  bankOnlyKnown: boolean;
  isPlaceholderData: boolean;
  scopeMismatch: boolean;
  /** The lines are narrowed (a workplace): the page holds part of the run, so only the server's run counts are whole. */
  narrowed?: boolean;
}) {
  if (input.scopeMismatch || !input.detail) {
    return {
      missingBankCount: 0,
      blockedLinesCount: 0,
      serverBankOnly: false,
      hasBankIssues: false,
      attentionCount: 0,
    };
  }
  const missingBankCount = input.detail.missing_bank_account_count;
  const exceptionsOpen = input.detail.exceptions_open;
  const blockedLinesCount = input.detail.calculation?.blocked_lines ?? 0;
  const allLinesLoaded =
    !input.narrowed && input.detail.lines_offset === 0 && input.detail.lines.length >= input.detail.lines_total;
  const serverBankOnly = missingBankCount > 0 && exceptionsOpen === 0 && blockedLinesCount === 0;
  const hasBankIssues = !input.isPlaceholderData ? serverBankOnly : input.bankOnlyKnown;
  const attentionCount = allLinesLoaded
    ? input.attentionOnPage
    : hasBankIssues
      ? missingBankCount
      : Math.max(missingBankCount, exceptionsOpen, blockedLinesCount, input.attentionOnPage);

  return {
    missingBankCount,
    blockedLinesCount,
    serverBankOnly,
    hasBankIssues,
    attentionCount,
  };
}

export function resolveVisibleRegisterLines(input: {
  scopeMismatch: boolean;
  lines: readonly PayrollLineSummary[];
  filter: RegisterFilterMode;
  findQuery: string;
  awaitingServerFilter: boolean;
  serverAttentionApplied: boolean;
}): PayrollLineSummary[] {
  if (input.scopeMismatch) return [];
  if (input.awaitingServerFilter) return [...input.lines];
  if (input.serverAttentionApplied) return filterRegisterLines(input.lines, "all", input.findQuery);
  return filterRegisterLines(input.lines, input.filter, input.findQuery);
}

export function resolveRunPagination(input: {
  detail?: PayrollRunDetail;
  visibleCount: number;
  defaultLimit: number;
}): RunPaginationState {
  const { detail, visibleCount, defaultLimit } = input;
  if (!detail) {
    return {
      pageLimit: defaultLimit,
      rangeFrom: 0,
      rangeTo: 0,
      hasPrevPage: false,
      hasNextPage: false,
      prevOffset: 0,
      prevCount: 0,
      nextOffset: 0,
      nextCount: 0,
      showBar: false,
    };
  }
  const pageLimit = detail.lines_limit > 0 ? detail.lines_limit : defaultLimit;
  const lineCount = detail.lines.length;
  const rangeFrom = lineCount > 0 ? detail.lines_offset + 1 : 0;
  const rangeTo = lineCount > 0 ? detail.lines_offset + lineCount : 0;
  const hasPrevPage = detail.lines_offset > 0;
  const hasNextPage = lineCount > 0 && rangeTo < detail.lines_total;
  const prevOffset = Math.max(0, detail.lines_offset - pageLimit);
  const prevCount = Math.min(pageLimit, detail.lines_offset);
  const nextOffset = rangeTo;
  const nextCount = hasNextPage ? Math.min(pageLimit, detail.lines_total - rangeTo) : 0;
  const hasMultiplePages = detail.lines_total > pageLimit || hasPrevPage || hasNextPage;
  const showBar = (detail.lines_total > 0 && visibleCount > 0) || hasMultiplePages;

  return {
    pageLimit,
    rangeFrom,
    rangeTo,
    hasPrevPage,
    hasNextPage,
    prevOffset,
    prevCount,
    nextOffset,
    nextCount,
    showBar,
  };
}

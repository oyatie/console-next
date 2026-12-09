// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useCallback, useEffect, useRef, useState } from "react";
import { keepPreviousData, useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { SEARCH_DEBOUNCE_MS } from "../../../lib/freshness";
import { readIdentity } from "../../../lib/query";
import { announce } from "../../../lib/react/announce";
import { useMarkActiveCachedQuery } from "../../../lib/react/cached-pages";
import { useCommand } from "../../../lib/react/command";
import { QueryState } from "../../../lib/react/query-state";
import { columnSelection } from "../../../lib/react/use-column-selection";
import { modulesQuery } from "../../../reference/onboarding/api";
import { APPROVAL_SUBMISSION_MODULE, moduleReady } from "../../../reference/onboarding/domain/modules";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { StatRow, type StatRowItem } from "../../../ui/key-value/key-value";
import { Worklist } from "../../../ui/patterns/worklist";
import { WorklistSearchField } from "../../../ui/patterns/worklist-parts";
import { SelectField } from "../../../ui/select/select-field";
import {
  approvalDocumentQuery,
  approvalPages,
  bulkDecideApprovals,
  decideApproval,
  fetchApprovalDocument,
  type ApprovalItem,
  type BulkApprovalDecisionItem,
  type BulkApprovalDecisionResult,
} from "../api";
import type { ApprovalBox } from "../domain/inbox";
import { decisionRefusalText } from "../present";
import { ApprovalBoxTabs } from "./approval-box-tabs";
import { ApprovalDecisionPanel } from "./approval-viewer";
import { ConsoleApprovalSideView, ConsoleApprovalsTable } from "./approvals-console";
import { useDecisionOffered } from "./use-approval-decision";
import { useApprovalsDesktop } from "./use-approvals-desktop";
import s from "./approvals-page.module.css";

export { ApprovalInboxView } from "./approval-inbox-view";

const route = getRouteApi("/app/approvals");
const ALL_SOURCES = "all";
const CLOSED = { sel: undefined, full: undefined };

function useApprovalsSearch() {
  const search = route.useSearch();
  const box: ApprovalBox = search.box ?? "pending";
  const { q: urlQuery = "", source } = search;
  const navigate = route.useNavigate();
  const selection = columnSelection(search, navigate);
  const filters = useRef<HTMLDivElement>(null);
  const set = useCallback((patch: { box?: Exclude<ApprovalBox, "pending">; q?: string; source?: string; sel?: string; full?: 1 }) => void navigate({ search: previous => ({ ...previous, ...patch }), replace: true, resetScroll: false }), [navigate]);
  const [query, setQuery] = useState(urlQuery);
  const pushed = useRef(urlQuery);
  useEffect(() => {
    if (urlQuery !== pushed.current) { pushed.current = urlQuery; setQuery(urlQuery); }
  }, [urlQuery]);
  useEffect(() => {
    const timer = setTimeout(() => {
      if (query === pushed.current) return;
      pushed.current = query;
      set({ q: query.trim() || undefined, ...CLOSED });
    }, SEARCH_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  }, [query, set]);
  const inboxQuery = approvalPages({ box, q: urlQuery || undefined, source });
  const inbox = useInfiniteQuery({ ...inboxQuery, placeholderData: keepPreviousData, refetchOnMount: "always" });
  useMarkActiveCachedQuery(readIdentity(inboxQuery), Boolean(inbox.data) && !inbox.isPlaceholderData);
  const pages = inbox.data?.pages;
  const first = pages?.[0];
  const items = pages?.flatMap(page => page.items) ?? [];
  const tabs = <ApprovalBoxTabs box={box} q={urlQuery || undefined} source={source} counts={first?.counts} />;
  const sourceOptions = [{ id: ALL_SOURCES, label: t("approvals.filters.allSources") }, ...(first?.sources ?? []).map(item => ({ id: item.key, label: t("approvals.source.count", { label: item.label, count: item.count }) }))];
  return { box, urlQuery, source, selection, filters, set, query, setQuery, inbox, first, items, tabs, sourceOptions };
}

function NewApprovalLink() {
  const modules = useQuery(modulesQuery);
  return moduleReady(modules.data, APPROVAL_SUBMISSION_MODULE) ? <Link to="/approvals/new" className={buttonClass("primary", { size: "sm" })}>{t("approvals.new.cta")}</Link> : null;
}

export function ApprovalsPage() {
  const { box, urlQuery, source, selection: { sel, full, expand, restore, select }, filters, set, query, setQuery, inbox, first, items, tabs, sourceOptions } = useApprovalsSearch();
  const isDesktop = useApprovalsDesktop();
  const [dismissedKey, setDismissedKey] = useState<string | null>(null);
  const [blockedKey, setBlockedKey] = useState<string | null>(null);
  const [receiptState, setReceiptState] = useState<{ id: string; text: string }>();
  const [checkedIds, setCheckedIds] = useState<string[]>([]);
  const [bulkResults, setBulkResults] = useState<BulkApprovalDecisionResult[] | null>(null);
  const [quickApproveId, setQuickApproveId] = useState<string | null>(null);
  const rows = useRef<HTMLDivElement>(null);
  const findBox = useRef<HTMLDivElement>(null);
  const baseFilterKey = `${box}|${urlQuery}|${source ?? ""}`;
  const blockedOnly = blockedKey === baseFilterKey;
  const visibleItems = blockedOnly ? items.filter(item => Boolean(item.decision_refusal)) : items;
  const filterKey = `${baseFilterKey}|${blockedOnly ? "1" : "0"}`;
  const effectiveSel = sel ?? (isDesktop && dismissedKey !== filterKey ? visibleItems[0]?.id : undefined);
  const activeCheckedIds = box === "pending" ? checkedIds.filter(id => visibleItems.some(item => item.id === id && !item.decision_refusal && !item.step_up_required)) : [];

  const quickApproveCmd = useCommand({
    run: async (item: ApprovalItem, key: string) => {
      try {
        const fresh = await fetchApprovalDocument(item.id);
        const stepUpRequired = Boolean(fresh.step_up_required || (fresh.my_actions.kind === "approve" && fresh.my_actions.step_up_required));
        return await decideApproval(item.id, { decision: "APPROVE", seen_fingerprint: fresh.fingerprint, opinion: "" }, key, { stepUpRequired });
      } catch {
        select(item.id);
        return null;
      }
    },
    invalidates: ["/api/v1/approvals"],
    onSuccess: (res, item) => {
      setQuickApproveId(null);
      if (!res) return;
      const msg = res.status === "IN_APPROVAL" ? t("approvals.receipt.approvedNext") : t("approvals.receipt.approvedFinal");
      setReceiptState({ id: item.id, text: msg });
      announce(msg);
    },
  });

  const bulkApproveCmd = useCommand({
    run: (batch: BulkApprovalDecisionItem[], key: string) => bulkDecideApprovals(batch, key),
    invalidates: ["/api/v1/approvals"],
    onSuccess: response => {
      setBulkResults(response.results);
      const decided = response.results.filter(r => r.status === "DECIDED").length;
      const refused = response.results.length - decided;
      announce(t("approvals.bulk.receipt", { decided, refused }));
      setCheckedIds([]);
    },
  });

  const handleToggleCheck = (id: string, checked: boolean) => {
    setCheckedIds(prev => (checked ? (prev.includes(id) ? prev : [...prev, id]) : prev.filter(item => item !== id)));
  };
  const handleToggleAll = (checked: boolean) => {
    const eligible = visibleItems.filter(item => item.box === "pending" && !item.decision_refusal && !item.step_up_required).map(item => item.id);
    setCheckedIds(checked ? eligible : []);
  };
  const handleQuickApprove = (item: ApprovalItem) => {
    setQuickApproveId(item.id);
    quickApproveCmd.mutate(item);
  };
  const handleBulkApprove = () => {
    const batch = visibleItems
      .filter(item => activeCheckedIds.includes(item.id))
      .map(item => ({ id: item.id, revision: item.revision ?? 1, decision: "APPROVE" as const }));
    if (batch.length > 0) bulkApproveCmd.mutate(batch);
  };

  const opened = useQuery({ ...approvalDocumentQuery(effectiveSel ?? ""), enabled: Boolean(effectiveSel), refetchOnMount: "always" });
  const available = !opened.isError && !opened.isPlaceholderData;
  const openedDoc = available && opened.data?.id === effectiveSel ? opened.data : undefined;
  const selected = available ? openedDoc ?? visibleItems.find(item => item.id === effectiveSel) ?? items.find(item => item.id === effectiveSel) : undefined;
  const offered = useDecisionOffered(openedDoc);
  const showFooterDecision = Boolean(openedDoc && (offered || receiptState?.id === openedDoc.id));
  const filtered = Boolean(urlQuery || source || blockedOnly);
  const reset = () => { setBlockedKey(null); setDismissedKey(null); setQuery(""); set({ q: undefined, source: undefined, ...CLOSED }); };
  const handleSelect = (id: string) => { setDismissedKey(null); select(id); };
  const handleClose = () => { setDismissedKey(filterKey); select(undefined); };
  const refusedCount = items.filter(item => Boolean(item.decision_refusal)).length;
  const showStats = Boolean(first && (first.counts[box] > 0 || items.length > 0 || filtered || first.sources.length > 0));
  const statItems: StatRowItem[] = showStats && first
    ? [
        {
          key: "all",
          label: t("approvals.console.all"),
          value: fmtNumber(first.counts[box]),
          active: !source && !blockedOnly,
          onPress: () => { setBlockedKey(null); setDismissedKey(null); set({ source: undefined, ...CLOSED }); },
        },
        ...first.sources.map(src => ({
          key: `src-${src.key}`,
          label: src.label,
          value: fmtNumber(src.count),
          active: !blockedOnly && source === src.key,
          onPress: () => { setBlockedKey(null); setDismissedKey(null); set({ source: source === src.key ? undefined : src.key, ...CLOSED }); },
        })),
        ...(refusedCount > 0
          ? [{
              key: "needs-check",
              label: t("approvals.console.needsCheck"),
              value: fmtNumber(refusedCount),
              tone: "warn" as const,
              active: blockedOnly,
              onPress: () => {
                const nextBaseFilterKey = `${box}|${urlQuery}|`;
                setDismissedKey(null);
                setBlockedKey(prev => (prev === baseFilterKey ? null : nextBaseFilterKey));
                if (source) set({ source: undefined, ...CLOSED });
                else select(undefined);
              },
            }]
          : first.sources.length <= 1 && items.length > 0
            ? [{ key: "actionable", label: t("approvals.console.actionable"), value: fmtNumber(items.length), tone: "ok" as const }]
            : []),
      ]
    : [];

  return (
    <Worklist
      q={inbox}
      viewportLock
      tabs={tabs}
      head={{ title: t("approvals.title"), titleId: "approvals-title", actions: <NewApprovalLink /> }}
      find={<div ref={findBox} data-list-find=""><WorklistSearchField label={t("approvals.filters.search")} value={query} onChange={setQuery} /></div>}
      filters={<div ref={filters} className={s.consoleFilters} role="group" aria-label={t("approvals.filters.label")}>
        <SelectField hideLabel label={t("approvals.filters.source")} placeholder={t("approvals.filters.allSources")} options={sourceOptions} value={source ?? ALL_SOURCES} onChange={id => { setBlockedKey(null); setDismissedKey(null); set({ source: id === ALL_SOURCES ? undefined : id, ...CLOSED }); }} />
        {filtered && <Button variant="ghost" size="sm" onClick={reset}>{t("approvals.filters.reset")}</Button>}
      </div>}
      stats={statItems.length > 0 ? <StatRow items={statItems} label={t("approvals.console.kpiLabel")} phoneCols={statItems.length >= 6 ? 3 : undefined} /> : undefined}
      list={() => (
        <div className={s.consoleListWrap}>
          {bulkResults ? (
            <div role="status" className={s.bulkReceipt}>
              <bdi>{t("approvals.bulk.receipt", { decided: bulkResults.filter(r => r.status === "DECIDED").length, refused: bulkResults.filter(r => r.status === "REFUSED").length })}</bdi>
              {bulkResults.filter(r => r.status === "REFUSED").map(r => (
                <bdi key={r.id}>{t("approvals.bulk.refusedItem", { id: r.id, reason: r.error_code ? decisionRefusalText(r.error_code) : r.message ?? t("approvals.viewer.unavailable") })}</bdi>
              ))}
            </div>
          ) : null}
          <ConsoleApprovalsTable
            ref={rows}
            items={visibleItems}
            sel={effectiveSel}
            onSelect={handleSelect}
            hasNext={!blockedOnly && inbox.hasNextPage}
            loadingMore={inbox.isFetchingNextPage}
            onMore={() => void inbox.fetchNextPage()}
            emptyTitle={t(`approvals.empty.${box}`)}
            selectable={box === "pending"}
            checkedIds={activeCheckedIds}
            onToggleCheck={handleToggleCheck}
            onToggleAll={handleToggleAll}
            onBulkApprove={handleBulkApprove}
            onClearSelection={() => setCheckedIds([])}
            bulkPending={bulkApproveCmd.isPending}
            quickApproveId={quickApproveId}
            onQuickApprove={handleQuickApprove}
          />
        </div>
      )}
      onSelect={handleSelect}
      full={full}
      onFull={on => {
        if (!on) restore();
        else if (sel) expand();
        else if (effectiveSel) { setDismissedKey(null); set({ sel: effectiveSel, full: 1 }); }
      }}
      record={effectiveSel ? {
        id: effectiveSel,
        label: t("approvals.document.title"),
        title: selected?.document_no ? `${t("home.worklist.selectedMeta")} · ${selected.document_no}` : t("approvals.document.title"),
        openInTab: { href: `/approvals/${encodeURIComponent(effectiveSel)}`, label: selected?.title ?? effectiveSel },
        onClose: handleClose,
        returnFocus: () => document.querySelector<HTMLElement>(`[data-id="${CSS.escape(effectiveSel)}"]`)
          ?? rows.current?.querySelector<HTMLElement>("[data-id]") ?? findBox.current?.querySelector("input"),
        footer: showFooterDecision && openedDoc ? (
          <ApprovalDecisionPanel
            key={openedDoc.id}
            document={openedDoc}
            receipt={receiptState?.id === openedDoc.id ? receiptState.text : undefined}
            onReceipt={text => setReceiptState({ id: openedDoc.id, text })}
            onDecisionStart={() => { if (!sel) select(openedDoc.id); }}
            docked
            compact
          />
        ) : undefined,
        children: <QueryState key={effectiveSel} q={opened} layout="record">{document => <ConsoleApprovalSideView document={document} />}</QueryState>,
      } : null}
      statusSegments={first ? [
        { id: "total", content: t("approvals.console.statusTotal", { count: first.counts[box] }) },
        ...(selected ? [{ id: "selected", tone: "strong" as const, content: t("approvals.console.statusSelected", { doc: selected.document_no ?? selected.title }) }] : []),
      ] : null}
    />
  );
}

const LazyApprovalNewPage = lazy(() => import("./approval-new-page").then(m => ({ default: m.ApprovalNewPage })));
export function ApprovalNew() { return <Suspense fallback={null}><LazyApprovalNewPage /></Suspense>; }

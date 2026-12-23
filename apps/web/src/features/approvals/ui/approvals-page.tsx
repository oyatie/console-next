// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { keepPreviousData, useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { SEARCH_DEBOUNCE_MS } from "../../../lib/freshness";
import { readIdentity } from "../../../lib/query";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { announce } from "../../../lib/react/announce";
import { useMarkActiveCachedQuery } from "../../../lib/react/cached-pages";
import { useCommand } from "../../../lib/react/command";
import { QueryState } from "../../../lib/react/query-state";
import { columnSelection } from "../../../lib/react/use-column-selection";
import { modulesQuery } from "../../../reference/onboarding/api";
import { APPROVAL_SUBMISSION_MODULE, moduleReady } from "../../../reference/onboarding/domain/modules";
import { Button, ToggleButton } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Worklist } from "../../../ui/patterns/worklist";
import { WorklistSearchField } from "../../../ui/patterns/worklist-parts";
import { SelectField } from "../../../ui/select/select-field";
import {
  approvalDocumentQuery,
  approvalPages,
  bulkDecideApprovals,
  presentStatus,
  type BulkApprovalDecisionItem,
  type BulkApprovalDecisionResult,
} from "../api";
import type { ApprovalBox } from "../domain/inbox";
import { bulkEligible, bulkReleased, bulkSelectAll, bulkToggle } from "../present";
import { ApprovalBoxTabs } from "./approval-box-tabs";
import { ApprovalDecisionPanel } from "./approval-viewer";
import { ConsoleApprovalSideView, ConsoleApprovalsTable } from "./approvals-console";
import { BulkOutcome } from "./bulk-outcome";
import { DECISION_READS, useDecisionOffered } from "./use-approval-decision";
import { useApprovalsDesktop } from "./use-approvals-desktop";
import s from "./approvals-page.module.css";

export { ApprovalInboxView } from "./approval-inbox-view";

const route = getRouteApi("/app/approvals");
const ALL_SOURCES = "all";
const CLOSED = { sel: undefined, full: undefined };
/** How long the receipt of a decision stands before the next request takes its place: read, and past a double click. */
const NEXT_OPENS_MS = 800;
/** How long a request that opened by itself is on screen before its buttons take a pointer. */
const POINTER_WAITS_MS = 1500;

/**
 * The decision on a request. Where the request opened `byItself`, its buttons came to stand under a resting pointer,
 * and a second press meant for the decision before would count here: the pointer waits. The keyboard does not, as its
 * focus went to the row and comes here only on purpose. Key it by the request.
 */
function PointerWaits({ byItself, children }: { byItself: boolean; children: ReactNode }) {
  const [waits, setWaits] = useState(byItself);
  useEffect(() => {
    const timer = setTimeout(() => setWaits(false), POINTER_WAITS_MS);
    return () => clearTimeout(timer);
  }, []);
  return <div className={waits ? s.pointerWaits : undefined}>{children}</div>;
}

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
  const allowReturnBulkPrint = useReleaseToggle("approvals-return-bulk-print");
  const [dismissedKey, setDismissedKey] = useState<string | null>(null);
  const [blockedKey, setBlockedKey] = useState<string | null>(null);
  const [receiptState, setReceiptState] = useState<{ id: string; text: string; decided?: string; below?: string; opened?: string }>();
  // The row below the request being decided, noted before the decision takes that one off the list.
  const below = useRef<string>(undefined);
  const [checkedIds, setCheckedIds] = useState<string[]>([]);
  const [bulkReceipt, setBulkReceipt] = useState<{ view: string; results: BulkApprovalDecisionResult[]; names: Record<string, string> } | null>(null);
  const rows = useRef<HTMLDivElement>(null);
  const findBox = useRef<HTMLDivElement>(null);
  // When the list empties under the keyboard, as after approving every row, focus goes to the search box.
  const findInput = useCallback(() => findBox.current?.querySelector("input"), []);
  const baseFilterKey = `${box}|${urlQuery}|${source ?? ""}`;
  const blockedOnly = blockedKey === baseFilterKey;
  // A receipt belongs to the box and filters it was sent from; a late answer for another view is dropped too.
  if (bulkReceipt && bulkReceipt.view !== baseFilterKey) setBulkReceipt(null);
  const visibleItems = blockedOnly ? items.filter(item => Boolean(item.decision_refusal)) : items;
  const filterKey = `${baseFilterKey}|${blockedOnly ? "1" : "0"}`;
  const effectiveSel = sel ?? (isDesktop && dismissedKey !== filterKey ? visibleItems[0]?.id : undefined);
  const bulkItems = box === "pending" ? bulkReleased(visibleItems, allowReturnBulkPrint) : [];
  const activeCheckedIds = checkedIds.filter(id => bulkItems.some(item => item.id === id && bulkEligible(item)));

  const bulkApproveCmd = useCommand({
    run: (batch: { items: BulkApprovalDecisionItem[]; names: Record<string, string>; view: string }, key: string) => bulkDecideApprovals(batch.items, key),
    invalidates: DECISION_READS,
    onSuccess: (response, batch) => {
      setBulkReceipt({ view: batch.view, results: response.results, names: batch.names });
      const decided = response.results.filter(r => r.status === "DECIDED").length;
      const refused = response.results.length - decided;
      announce(t("approvals.bulk.receipt", { decided, refused }));
      setReceiptState(undefined);
      setCheckedIds([]);
    },
  });

  const handleToggleCheck = (id: string, checked: boolean) => setCheckedIds(bulkToggle(activeCheckedIds, id, checked));
  const handleToggleAll = (checked: boolean) => setCheckedIds(checked ? bulkSelectAll(bulkItems) : []);
  const handleBulkApprove = () => {
    const chosen = visibleItems.filter(item => activeCheckedIds.includes(item.id) && item.revision != null);
    if (chosen.length === 0) return;
    bulkApproveCmd.mutate({
      items: chosen.map(item => ({ id: item.id, revision: item.revision!, decision: "APPROVE" as const, ...(item.leave ? { charge_units: item.leave.charge_units } : {}) })),
      names: Object.fromEntries(chosen.map(item => [item.id, item.leave ? item.title : item.document_no || item.title])),
      view: baseFilterKey,
    });
  };

  const opened = useQuery({ ...approvalDocumentQuery(effectiveSel ?? ""), enabled: Boolean(effectiveSel), refetchOnMount: "always" });
  const available = !opened.isError && !opened.isPlaceholderData;
  const openedDoc = available && opened.data?.id === effectiveSel ? opened.data : undefined;
  const selected = available ? openedDoc ?? visibleItems.find(item => item.id === effectiveSel) ?? items.find(item => item.id === effectiveSel) : undefined;
  const offered = useDecisionOffered(openedDoc);
  const showFooterDecision = Boolean(openedDoc && (offered || receiptState?.id === openedDoc.id));
  // Once leave is decided the request below it opens, or the first that still waits.
  const decided = box === "pending" ? receiptState?.decided : undefined;
  const next = decided && receiptState && !receiptState.opened && effectiveSel === receiptState.id
    ? (visibleItems.find(item => item.id === receiptState.below) ?? visibleItems.find(item => item.id !== receiptState.id))?.id
    : undefined;
  useEffect(() => {
    if (!next || !decided) return;
    const timer = setTimeout(() => {
      const at = document.activeElement;
      // Focus was on the decision that is gone; anywhere else the person put it, it stays.
      if (at === document.body || at?.closest('[data-pane="record"]')) rows.current?.querySelector<HTMLElement>(`[data-id="${CSS.escape(next)}"]`)?.focus();
      setReceiptState(last => last && { ...last, opened: next });
      announce(decided);
      set({ sel: next });
    }, NEXT_OPENS_MS);
    return () => clearTimeout(timer);
  }, [next, decided, set]);
  // Until the next decision, who was decided last stands with whatever request is open.
  const said = receiptState?.id === effectiveSel ? undefined : decided;
  const decision = showFooterDecision && openedDoc ? (
    <ApprovalDecisionPanel
      document={openedDoc}
      receipt={receiptState?.id === openedDoc.id ? receiptState.text : undefined}
      onReceipt={(text, status) => setReceiptState({
        id: openedDoc.id, text, below: below.current,
        decided: openedDoc.leave ? `${openedDoc.requester?.name ?? openedDoc.title} · ${presentStatus(status, true).label}` : undefined,
      })}
      onDecisionStart={() => {
        below.current = visibleItems[visibleItems.findIndex(item => item.id === openedDoc.id) + 1]?.id;
        if (!sel) select(openedDoc.id);
      }}
      docked
      compact
    />
  ) : undefined;
  const filtered = Boolean(urlQuery || source || blockedOnly);
  const reset = () => { setBlockedKey(null); setDismissedKey(null); setQuery(""); set({ q: undefined, source: undefined, ...CLOSED }); };
  const handleSelect = (id: string) => { setDismissedKey(null); select(id); };
  const handleClose = () => { setDismissedKey(filterKey); select(undefined); };
  const refusedCount = items.filter(item => Boolean(item.decision_refusal)).length;
  // The rows the server refuses to decide here, as a filter of their own beside the type.
  const toggleNeedsCheck = () => {
    setDismissedKey(null);
    setBlockedKey(prev => (prev === baseFilterKey ? null : `${box}|${urlQuery}|`));
    if (source) set({ source: undefined, ...CLOSED });
    else select(undefined);
  };

  return (
    <Worklist
      q={inbox}
      viewportLock
      tabs={tabs}
      head={{ title: t("approvals.title"), titleId: "approvals-title", actions: <NewApprovalLink /> }}
      // The needs-check chip and reset come after the search, so neither arriving moves the type or the search.
      find={<>
        <div ref={findBox} data-list-find=""><WorklistSearchField label={t("approvals.filters.search")} value={query} onChange={setQuery} /></div>
        {(refusedCount > 0 || blockedOnly) && <ToggleButton look="chip" size="sm" pressed={blockedOnly} count={fmtNumber(refusedCount)} countTone="warn" onClick={toggleNeedsCheck}>{t("approvals.console.needsCheck")}</ToggleButton>}
        {filtered && <Button variant="ghost" size="sm" onClick={reset}>{t("approvals.filters.reset")}</Button>}
      </>}
      filters={<div ref={filters} className={s.consoleFilters} role="group" aria-label={t("approvals.filters.label")}>
        <SelectField hideLabel label={t("approvals.filters.source")} placeholder={t("approvals.filters.allSources")} options={sourceOptions} value={source ?? ALL_SOURCES} onChange={id => { setBlockedKey(null); setDismissedKey(null); set({ source: id === ALL_SOURCES ? undefined : id, ...CLOSED }); }} />
      </div>}
      list={() => (
        <div className={s.consoleListWrap}>
          <BulkOutcome error={bulkApproveCmd.error} receipt={bulkReceipt} />
          <ConsoleApprovalsTable
            ref={rows}
            items={visibleItems}
            sel={effectiveSel}
            onSelect={handleSelect}
            hasNext={!blockedOnly && inbox.hasNextPage}
            loadingMore={inbox.isFetchingNextPage}
            onMore={() => void inbox.fetchNextPage()}
            emptyTitle={t(`approvals.empty.${box}`)}
            selectable={box === "pending" && (allowReturnBulkPrint || bulkItems.length > 0)}
            checkable={bulkItems}
            checkedIds={activeCheckedIds}
            onToggleCheck={handleToggleCheck}
            onToggleAll={handleToggleAll}
            onBulkApprove={handleBulkApprove}
            onClearSelection={() => setCheckedIds([])}
            bulkPending={bulkApproveCmd.isPending}
            emptiedFocus={findInput}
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
        footer: openedDoc && (said || decision) ? <div className={s.decision}>
          {said && <div>{said}</div>}
          <PointerWaits key={openedDoc.id} byItself={receiptState?.opened === openedDoc.id}>{decision}</PointerWaits>
        </div> : undefined,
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

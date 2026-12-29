// SPDX-License-Identifier: LicenseRef-Proprietary
import { useCallback, type ReactNode, type Ref } from "react";
import { Link } from "@tanstack/react-router";
import { ChevronDown } from "lucide-react";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { ActionBar } from "../../../ui/action-bar/action-bar";
import { Button, Check } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { DueCell } from "../../../ui/due-cell/due-cell";
import { EmptyState } from "../../../ui/empty-state";
import { WorklistMoreBar } from "../../../ui/patterns/worklist-parts";
import { Table, type Column } from "../../../ui/table";
import type { ApprovalItem } from "../api";
import { bulkEligible, dueDaysRemaining, MAX_BULK_APPROVALS } from "../present";
import { leaveColumns } from "./leave-document";
import s from "./approvals-page.module.css";

export { ConsoleApprovalSideView } from "./approvals-side-view";

export function ConsoleApprovalsTable({
  ref,
  items,
  sel,
  onSelect,
  hasNext,
  loadingMore,
  onMore,
  emptyTitle,
  selectable = false,
  checkable = items,
  checkedIds = [],
  onToggleCheck,
  onToggleAll,
  onBulkApprove,
  onClearSelection,
  bulkPending = false,
  notice,
  emptiedFocus,
}: {
  /** The box around the rows, drawn while there are any. */
  ref?: Ref<HTMLDivElement>;
  items: ApprovalItem[];
  sel?: string;
  onSelect: (id: string) => void;
  hasNext?: boolean;
  loadingMore?: boolean;
  onMore?: () => void;
  emptyTitle: string;
  selectable?: boolean;
  /** The rows whose kind is released for bulk approval; all of them unless told. */
  checkable?: readonly ApprovalItem[];
  checkedIds?: readonly string[];
  onToggleCheck?: (id: string, checked: boolean) => void;
  onToggleAll?: (checked: boolean) => void;
  onBulkApprove?: () => void;
  onClearSelection?: () => void;
  bulkPending?: boolean;
  /** What is said of the ticked rows, in the bar under them. */
  notice?: ReactNode;
  /** Where focus goes when the last rows leave while it is among them, rather than the page body. */
  emptiedFocus?: () => HTMLElement | null | undefined;
}) {
  // The due column and the delegate marks ship with the return, bulk and print release, whose board is still proposed.
  const proposed = useReleaseToggle("approvals-return-bulk-print");
  const withBar = useCallback((actions: HTMLDivElement | null) => {
    if (!actions) return;
    // It may come up over the paper just ticked: that one comes out above it.
    const ticked = actions.closest("[data-selectable]")?.querySelectorAll("[data-id]:has(input:checked)");
    if (ticked?.length === 1) ticked[0]!.scrollIntoView({ block: "nearest" });
    // It goes away under a focused Clear or Approve: focus moves to select all, so the keyboard keeps its place.
    return () => {
      const focused = document.activeElement;
      if (focused && focused !== document.body && !actions.contains(focused)) return;
      const table = actions.closest("[data-selectable]");
      table?.querySelector<HTMLInputElement>('th[scope="col"] input[type="checkbox"]')?.focus();
      // Where no row left can be ticked, select all goes with the bar.
      queueMicrotask(() => { if (document.activeElement === document.body) table?.querySelector<HTMLElement>("[data-id]")?.focus(); });
    };
  }, []);
  const root = useCallback((table: HTMLDivElement | null) => {
    if (typeof ref === "function") ref(table); else if (ref) ref.current = table;
    if (!table) return;
    return () => {
      if (typeof ref === "function") ref(null); else if (ref) ref.current = null;
      if (!table.contains(document.activeElement)) return;
      // Only when the table has left the page and taken focus with it, not when this ref is swapped.
      queueMicrotask(() => { if (!table.isConnected && document.activeElement === document.body) emptiedFocus?.()?.focus(); });
    };
  }, [ref, emptiedFocus]);
  if (items.length === 0) {
    return <EmptyState title={emptyTitle} reason={t("approvals.empty.reason")} />;
  }

  const eligible = new Set(checkable.filter(bulkEligible));
  const eligibleCount = eligible.size;
  const leaveOnly = items.every(item => item.leave);
  const checkedSet = new Set(checkedIds);
  // Select all stops at the batch limit, so "all" is every eligible row up to that limit.
  const allChecked = eligibleCount > 0 && checkedSet.size >= Math.min(eligibleCount, MAX_BULK_APPROVALS);
  const atCap = checkedSet.size >= MAX_BULK_APPROVALS;

  const ticks = Boolean(selectable && eligibleCount > 0 && onToggleCheck && onToggleAll);
  const selectColumn: Column<ApprovalItem>[] =
    ticks && onToggleCheck && onToggleAll
      ? [
          {
            header: (
              <Check
                aria-label={t("approvals.select.all")}
                checked={allChecked}
                onChange={onToggleAll}
              />
            ),
            card: "omit" as const,
            fit: true,
            cell: (item: ApprovalItem) =>
              eligible.has(item) ? (
                <div role="presentation" onClick={e => e.stopPropagation()}>
                  <Check
                    aria-label={t("approvals.select.row", { title: item.title })}
                    checked={checkedSet.has(item.id)}
                    onChange={checked => onToggleCheck(item.id, checked)}
                  />
                </div>
              ) : null,
          },
        ]
      : [];
  const columns: Column<ApprovalItem>[] = leaveOnly ? [...selectColumn, ...leaveColumns(items)] : [
    ...selectColumn,
    {
      header: t("approvals.col.status"),
      card: "status",
      fit: true,
      cell: item => (
        <div className={s.statusCell}>
          <Chip tone={item.status.tone}>{item.status.label}</Chip>
          {proposed && item.delegated_from ? (
            <bdi title={t("approvals.delegate.for", { name: item.delegated_from.name })}>
              <Chip tone="info">{t("approvals.delegate.badge")}</Chip>
            </bdi>
          ) : null}
        </div>
      ),
    },
    {
      header: t("approvals.field.documentNo"),
      card: "omit",
      fit: true,
      wide: true,
      cell: item => <bdi className="num muted" title={item.document_no ?? "—"}>{item.document_no ?? "—"}</bdi>,
    },
    {
      header: t("approvals.col.title"),
      card: "fact",
      cell: item => <bdi className={s.consoleTitle} title={item.title}>{item.title}</bdi>,
    },
    {
      header: t("approvals.col.source"),
      card: "title",
      fit: true,
      cell: item => {
        const phoneMeta = [
          item.document_no,
          item.source.label,
          item.requester?.name,
          item.effective_date ? fmtDate(item.effective_date) : null,
        ]
          .filter(Boolean)
          .join(" · ");
        return (
          <>
            <bdi className={s.consoleDesktopSource}>{item.source.label}</bdi>
            <bdi className={s.consolePhoneMeta} title={phoneMeta}>
              {phoneMeta}
            </bdi>
          </>
        );
      },
    },
    {
      header: t("approvals.preview.route"),
      card: "omit",
      fit: true,
      wide: true,
      cell: item => {
        if (!item.route.length) return "—";
        const fullRoute = item.route
          .map(step =>
            `${t(`uiChainStepper.state.${step.state}`)} ${[
              step.label,
              step.assignee,
              proposed && step.acted_as_delegate_for?.name ? t("approvals.delegate.for", { name: step.acted_as_delegate_for.name }) : null,
            ]
              .filter(Boolean)
              .join(" · ")}`.trim(),
          )
          .join(" → ");
        const idx = item.route.findIndex(step => step.state === "current" || step.state === "failed");
        const step = idx >= 0 ? item.route[idx] : undefined;
        const summary = step
          ? t("approvals.console.routeStep", {
              n: idx + 1,
              total: item.route.length,
              who: step.assignee || step.label,
              state:
                step.state === "failed"
                  ? step.decision === "RETURNED"
                    ? t("approvals.status.returned")
                    : t("home.inbox.outcome.REJECTED")
                  : t("orgChange.chain.current"),
            })
          : t("approvals.console.routeDone", { total: item.route.length });
        return (
          <bdi className={`${s.consoleRoute} muted`} title={fullRoute}>
            {summary}
          </bdi>
        );
      },
    },
    ...(proposed
      ? [
          {
            header: t("approvals.col.dueAt"),
            card: "omit" as const,
            fit: true,
            wide: true,
            cell: (item: ApprovalItem) => <DueCell days={dueDaysRemaining(item.due_at)} />,
          },
        ]
      : []),
    {
      header: t("approvals.col.requester"),
      card: "omit",
      fit: true,
      wide: true,
      cell: item => item.requester?.name ?? "—",
    },
    {
      header: t("approvals.col.requestedAt"),
      card: "omit",
      fit: true,
      wide: true,
      cell: item => (
        <time className="num muted" dateTime={item.requested_at}>
          {fmtDate(item.requested_at)}
        </time>
      ),
    },
    {
      header: t("home.worklist.col.action"),
      card: "action",
      fit: true,
      cell: item => (
        <div role="presentation" className={s.inlineActions} onClick={e => e.stopPropagation()}>
          <Link
            to="/approvals/$approvalId"
            params={{ approvalId: item.id }}
            className={buttonClass("secondary", { size: "sm" })}
          >
            {t("home.inbox.open")}
          </Link>
        </div>
      ),
    },
  ];

  return (
    <div ref={root} className={s.consoleTable} data-selectable={ticks ? "true" : undefined} data-due={proposed || undefined} data-leave={leaveOnly || undefined}>
      {selectable && (checkedIds.length > 0 || notice) && onBulkApprove ? (
        <ActionBar
          sticky
          notice={notice}
          consequence={checkedIds.length > 0 && <>
            <bdi>{t("approvals.bulk.selected", { count: checkedIds.length })}</bdi>
            {atCap ? <bdi data-bulk-cap="">{t("approvals.bulk.cap", { max: MAX_BULK_APPROVALS })}</bdi> : null}
          </>}
          actions={
            // Emptied from elsewhere, the bar stays for what is said of it: its hidden buttons give the focus up as if gone.
            <div key={String(checkedIds.length === 0)} ref={withBar} className={s.bulkActions} data-empty={checkedIds.length === 0 || undefined}>
              {onClearSelection ? (
                <Button variant="ghost" size="sm" disabled={bulkPending} onClick={onClearSelection}>
                  {t("approvals.bulk.clear")}
                </Button>
              ) : null}
              <Button variant="primary" size="sm" disabled={bulkPending} onClick={onBulkApprove}>
                {t("approvals.bulk.approve")}
              </Button>
            </div>
          }
        />
      ) : null}
      <Table
        label={t("approvals.list")}
        density="compact"
        mobileLayout={leaveOnly ? "cards" : "compact"}
        rows={items}
        rowId={item => item.id}
        selected={sel}
        onSelect={onSelect}
        onToggle={ticks ? id => { if (checkable.some(item => item.id === id && bulkEligible(item))) onToggleCheck?.(id, !checkedSet.has(id)); } : undefined}
        columns={columns}
      />
      {hasNext && (
        <WorklistMoreBar>
          <Button variant="ghost" size="sm" disabled={loadingMore} onClick={onMore}>
            <ChevronDown size={14} aria-hidden="true" />
            {t("approvals.more")}
          </Button>
        </WorklistMoreBar>
      )}
    </div>
  );
}

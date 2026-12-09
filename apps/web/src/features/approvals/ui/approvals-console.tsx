// SPDX-License-Identifier: LicenseRef-Proprietary
import type { Ref } from "react";
import { Link } from "@tanstack/react-router";
import { ChevronDown } from "lucide-react";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { ActionBar } from "../../../ui/action-bar/action-bar";
import { Button, Check } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { DueCell } from "../../../ui/due-cell/due-cell";
import { EmptyState } from "../../../ui/empty-state";
import { WorklistMoreBar } from "../../../ui/patterns/worklist-parts";
import { Table, type Column } from "../../../ui/table";
import type { ApprovalItem } from "../api";
import { dueDaysRemaining } from "../present";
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
  checkedIds = [],
  onToggleCheck,
  onToggleAll,
  onBulkApprove,
  onClearSelection,
  bulkPending = false,
  quickApproveId,
  onQuickApprove,
  onQuickReview,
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
  checkedIds?: readonly string[];
  onToggleCheck?: (id: string, checked: boolean) => void;
  onToggleAll?: (checked: boolean) => void;
  onBulkApprove?: () => void;
  onClearSelection?: () => void;
  bulkPending?: boolean;
  quickApproveId?: string | null;
  onQuickApprove?: (item: ApprovalItem) => void;
  onQuickReview?: (id: string) => void;
}) {
  if (items.length === 0) {
    return <EmptyState title={emptyTitle} reason={t("approvals.empty.reason")} />;
  }

  const eligibleIds = items.filter(item => item.box === "pending" && !item.decision_refusal).map(item => item.id);
  const checkedSet = new Set(checkedIds);
  const allChecked = eligibleIds.length > 0 && eligibleIds.every(id => checkedSet.has(id));

  const columns: Column<ApprovalItem>[] = [
    ...(selectable && onToggleCheck && onToggleAll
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
            wide: true,
            cell: (item: ApprovalItem) =>
              item.box === "pending" && !item.decision_refusal ? (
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
      : []),
    {
      header: t("approvals.col.status"),
      card: "status",
      fit: true,
      cell: item => (
        <div className={s.statusCell}>
          <Chip tone={item.status.tone}>{item.status.label}</Chip>
          {item.delegated_from ? (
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
              step.acted_as_delegate_for?.name ? t("approvals.delegate.for", { name: step.acted_as_delegate_for.name }) : null,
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
    {
      header: t("approvals.col.dueAt"),
      card: "omit",
      fit: true,
      wide: true,
      cell: item => <DueCell days={dueDaysRemaining(item.due_at)} />,
    },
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
          {fmtDate(item.requested_at.slice(0, 10))}
        </time>
      ),
    },
    {
      header: t("home.worklist.col.action"),
      card: "action",
      fit: true,
      cell: item => {
        const canQuickApprove = item.box === "pending" && !item.decision_refusal && !item.step_up_required && Boolean(onQuickApprove);
        const canQuickReview = item.box === "pending" && !item.decision_refusal && Boolean(onQuickReview);
        return (
          <div role="presentation" className={s.inlineActions} onClick={e => e.stopPropagation()}>
            {canQuickApprove && onQuickApprove ? (
              <Button
                variant="primary"
                size="sm"
                disabled={quickApproveId === item.id}
                onClick={() => onQuickApprove(item)}
              >
                {t("approvals.inline.approve")}
              </Button>
            ) : null}
            {canQuickReview && onQuickReview ? (
              <>
                <Button variant="ghost" size="sm" onClick={() => onQuickReview(item.id)}>
                  {t("approvals.inline.return")}
                </Button>
                <Button variant="ghost" size="sm" onClick={() => onQuickReview(item.id)}>
                  {t("approvals.inline.reject")}
                </Button>
              </>
            ) : null}
            <Link
              to="/approvals/$approvalId"
              params={{ approvalId: item.id }}
              className={buttonClass("secondary", { size: "sm" })}
            >
              {t("home.inbox.open")}
            </Link>
          </div>
        );
      },
    },
  ];

  return (
    <div ref={ref} className={s.consoleTable} data-selectable={selectable && onToggleCheck && onToggleAll ? "true" : undefined}>
      {selectable && checkedIds.length > 0 && onBulkApprove ? (
        <ActionBar
          consequence={<bdi>{t("approvals.bulk.selected", { count: checkedIds.length })}</bdi>}
          actions={
            <>
              {onClearSelection ? (
                <Button variant="ghost" size="sm" disabled={bulkPending} onClick={onClearSelection}>
                  {t("approvals.bulk.clear")}
                </Button>
              ) : null}
              <Button variant="primary" size="sm" disabled={bulkPending} onClick={onBulkApprove}>
                {t("approvals.bulk.approve")}
              </Button>
            </>
          }
        />
      ) : null}
      <Table
        label={t("approvals.list")}
        density="compact"
        mobileLayout="compact"
        rows={items}
        rowId={item => item.id}
        selected={sel}
        onSelect={onSelect}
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

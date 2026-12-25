// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { ChevronDown, ChevronRight } from "lucide-react";
import { t } from "@console/i18n";
import { OutcomeLink } from "../../../lib/react/outcome-link";
import { Button, Check } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { DueCell } from "../../../ui/due-cell/due-cell";
import { WorklistMoreBar, WorklistReason } from "../../../ui/patterns/worklist-parts";
import { Table, type Column } from "../../../ui/table";
import type { AttentionInboxItem } from "../domain/inbox-filter";
import {
  hasDistinctTaskLead,
  inlineDecisionClass,
  isInlineApprovalDecidable,
  isStatutoryDeadline,
  shortMonthDay,
  type OptionalWorklistColumn,
} from "../domain/inline-decide";
import { ntsAnchor, personOrPeople, reasonLines, recordAction, taskTitleKey, type RowAction } from "./grouped-queue";
import s from "./worklist-console.module.css";
import { CompactSubject } from "./worklist-subject";

function taskLead(item: AttentionInboxItem): string {
  return hasDistinctTaskLead(item) ? item.title.trim() : t(taskTitleKey(item));
}

function resolveRowAction(
  item: AttentionInboxItem,
  customInline: ReactNode,
  action: RowAction | undefined,
  focusAfter: string | undefined,
): ReactNode {
  if (customInline) return customInline;
  const link = item.links?.[0];
  if (link?.kind === "approval_run") {
    return (
      <Link to="/approvals/$approvalId" params={{ approvalId: link.id }} className={buttonClass("secondary", { size: "sm" })}>
        {t("home.inbox.open")}
      </Link>
    );
  }
  const suppressCommand =
    item.can_decide === false && item.links?.[0]?.kind === "org_change" && item.context?.command === "approve";
  if (suppressCommand) return recordAction(item, undefined, undefined, focusAfter);
  const decisionClass = inlineDecisionClass(item);
  if (decisionClass !== null && !isInlineApprovalDecidable(item)) return recordAction(item, action, undefined, focusAfter);
  return recordAction(item, undefined, "home.inbox.open", focusAfter);
}

function consoleReasonText(item: AttentionInboxItem, taskLabel: string): string {
  const direct = item.context?.reason?.trim();
  if (
    direct &&
    !item.kind.startsWith("org_change") &&
    !item.context?.unlock?.exceptionId &&
    direct !== item.title &&
    direct !== taskLabel
  ) {
    return direct;
  }
  return reasonLines(item).join(" · ");
}

export function ConsoleWorklistTable({
  items, selected, onSelect, onOpen, checkedIds, onToggleCheck, onToggleIds, onToggleAll,
  shownCols, action, inlineRowAction, focusAfter, extra, moreCount, moreLabel, moreLink, morePending, onMore,
}: {
  items: readonly AttentionInboxItem[];
  selected?: string;
  onSelect?: (id: string) => void;
  onOpen?: (id: string) => void;
  checkedIds: ReadonlySet<string>;
  onToggleCheck: (id: string, next: boolean) => void;
  onToggleIds?: (ids: readonly string[], next: boolean) => void;
  onToggleAll: (next: boolean) => void;
  shownCols: ReadonlySet<OptionalWorklistColumn>;
  action?: RowAction;
  inlineRowAction?: (item: AttentionInboxItem, onSelectReject: () => void) => ReactNode;
  focusAfter?: string;
  extra?: RowAction;
  moreCount?: number;
  moreLabel?: string;
  moreLink?: ReactNode;
  morePending?: boolean;
  onMore?: () => void;
}) {
  const [expanded, setExpanded] = useState<Set<string>>(() => new Set());
  const canMore = Boolean(onMore) && (moreCount ?? 0) > 0;
  const tableSectionRef = useRef<HTMLDivElement>(null);
  const pendingFoldFocus = useRef<{ rowId: string; button: boolean } | null>(null);

  useEffect(() => {
    const pending = pendingFoldFocus.current;
    if (!pending) return;
    pendingFoldFocus.current = null;
    const selector = pending.button
      ? `[data-id="${CSS.escape(pending.rowId)}"] button`
      : `[data-id="${CSS.escape(pending.rowId)}"]`;
    tableSectionRef.current?.querySelector<HTMLElement>(selector)?.focus();
  }, [expanded]);

  const folds = new Map<string, AttentionInboxItem[]>();
  for (const item of items) {
    const normalized = item.kind === "home_branch_review" ? { ...item, kind: "unplaced" } : item;
    const key = normalized.fold_key
      ? JSON.stringify([normalized.kind, normalized.fold_key, normalized.due ?? null])
      : normalized.id;
    const list = folds.get(key) ?? [];
    list.push(normalized);
    folds.set(key, list);
  }
  const topRows: AttentionInboxItem[] = [];
  const foldedMap = new Map<string, AttentionInboxItem[]>();
  for (const group of folds.values()) {
    const lead = group[0]!;
    topRows.push(lead);
    if (group.length > 1) foldedMap.set(lead.id, group);
  }
  const displayRows = topRows.flatMap(lead => {
    const group = foldedMap.get(lead.id);
    if (group && expanded.has(lead.id)) return group;
    return [lead];
  });

  const toggleFold = (id: string, focusButton = false) =>
    setExpanded(prev => {
      const next = new Set(prev);
      const willExpand = !next.delete(id);
      if (willExpand) next.add(id);
      pendingFoldFocus.current = {
        rowId: willExpand ? id : `fold:${id}`,
        button: focusButton,
      };
      return next;
    });

  const isCollapsedFold = (item: AttentionInboxItem) => {
    const group = foldedMap.get(item.id);
    return Boolean(group && group[0]?.id === item.id && !expanded.has(item.id));
  };
  const rowKey = (item: AttentionInboxItem) => (isCollapsedFold(item) ? `fold:${item.id}` : item.id);
  const handleSelect = onSelect
    ? (id: string) => {
        if (id.startsWith("fold:")) toggleFold(id.slice(5), false);
        else onSelect(id);
      }
    : undefined;
  const handleOpen = onOpen
    ? (id: string) => {
        if (id.startsWith("fold:")) toggleFold(id.slice(5), false);
        else onOpen(id);
      }
    : undefined;

  const toggleGroup = (ids: readonly string[], next: boolean) => {
    if (onToggleIds) onToggleIds(ids, next);
    else for (const id of ids) onToggleCheck(id, next);
  };

  const allChecked = items.length > 0 && items.every(row => checkedIds.has(row.id));

  const columns: Column<AttentionInboxItem>[] = [
    {
      header: (
        <div role="presentation" onClick={e => e.stopPropagation()}>
          <Check aria-label={t("home.worklist.selectAll")} checked={allChecked} onChange={onToggleAll} />
        </div>
      ),
      fit: true,
      card: "omit",
      cell: item => {
        const group = isCollapsedFold(item) ? foldedMap.get(item.id)! : [item];
        const taskLabel = t(taskTitleKey(item));
        const rowLabel = group.length > 1 ? t("home.inbox.foldCount", { kind: taskLabel, count: group.length }) : `${taskLabel} ${personOrPeople(item)}`;
        return (
          <div role="presentation" onClick={e => e.stopPropagation()}>
            <Check
              aria-label={t("home.worklist.selectRow", { title: rowLabel })}
              checked={group.every(entry => checkedIds.has(entry.id))}
              onChange={next => toggleGroup(group.map(entry => entry.id), next)}
            />
          </div>
        );
      },
    },
    {
      header: t("home.worklist.col.remaining"),
      fit: true,
      card: "status",
      cell: item => <DueCell days={item.days_remaining} fill />,
    },
  ];

  if (shownCols.has("date")) {
    columns.push({
      header: t("home.inbox.column.due"),
      fit: true,
      wide: true,
      cell: item => {
        const md = shortMonthDay(item.due);
        return md ? <bdi className={`${s.dateCol} muted num`}>{md}</bdi> : null;
      },
    });
  }

  columns.push(
    {
      header: t("home.worklist.col.task"),
      fit: true,
      card: "fact",
      cell: item => {
        const group = foldedMap.get(item.id);
        const isLeadFold = group?.[0]?.id === item.id && !expanded.has(item.id);
        const taskTitle = t(taskTitleKey(item));
        if (group && group[0]?.id === item.id) {
          const isOpen = expanded.has(item.id);
          return (
            <div className={s.taskCell} role="presentation" id={ntsAnchor(item)} onClick={e => e.stopPropagation()}>
              <Button variant="ghost" size="sm" className={s.foldBtn} aria-expanded={isOpen} onClick={() => toggleFold(item.id, true)}>
                <ChevronRight size={14} aria-hidden="true" data-expanded={isOpen || undefined} />
                <strong>{isLeadFold ? t("home.inbox.foldCount", { kind: taskTitle, count: group.length }) : taskTitle}</strong>
              </Button>
            </div>
          );
        }
        return (
          <div className={s.taskCell} role="presentation" id={ntsAnchor(item)} onClick={e => { if (e.target instanceof Element && e.target.closest("a, button")) e.stopPropagation(); }}>
            <strong>{taskLead(item)}</strong>
            {item.context?.command_id ? <OutcomeLink id={item.context.command_id} /> : null}
          </div>
        );
      },
    },
    {
      header: t("home.worklist.col.subjectDetail"),
      card: "title",
      cell: item => <CompactSubject item={item} />,
    },
  );

  if (shownCols.has("reason")) {
    columns.push({
      header: t("home.inbox.record.reason"),
      wide: true,
      cell: item => {
        const text = consoleReasonText(item, t(taskTitleKey(item)));
        return text ? <WorklistReason title={text} whole={Boolean(item.context?.refused)}>{text}</WorklistReason> : null;
      },
    });
  }

  if (shownCols.has("statutory")) {
    columns.push({
      header: t("home.worklist.col.statutory"),
      fit: true,
      wide: true,
      cell: item => (isStatutoryDeadline(item) ? <Chip tone="outline">{t("home.worklist.statutoryBadge")}</Chip> : null),
    });
  }

  if (shownCols.has("action")) {
    columns.push({
      header: t("home.worklist.col.action"),
      fit: true,
      card: "action",
      cell: item => {
        const group = foldedMap.get(item.id);
        if (group && group[0]?.id === item.id && !expanded.has(item.id)) return null;
        const customInline = inlineRowAction?.(item, () => onSelect?.(item.id));
        const fallbackAction = resolveRowAction(item, customInline, action, focusAfter);
        const snoozeControl = extra?.(item);
        if (!fallbackAction && !snoozeControl) return null;
        return (
          <div role="presentation" className={s.actionsCell} onClick={e => e.stopPropagation()}>
            {fallbackAction}
            {snoozeControl}
          </div>
        );
      },
    });
  }

  const moreFooter = canMore || moreLink ? (
    <WorklistMoreBar>
      {canMore ? (
        <Button variant="ghost" size="sm" disabled={morePending} onClick={onMore}>
          <ChevronDown size={14} aria-hidden="true" />
          {moreLabel ?? t("home.worklist.moreCount", { count: moreCount })}
        </Button>
      ) : null}
      {moreLink}
    </WorklistMoreBar>
  ) : null;

  return (
    <div ref={tableSectionRef} className={s.tableSection}>
      <Table
        label={t("home.inbox.title")}
        density="compact"
        mobileLayout="compact"
        rows={displayRows}
        rowId={rowKey}
        selected={selected}
        onSelect={handleSelect}
        onOpen={handleOpen}
        columns={columns}
        footerRow={moreFooter ? { key: "more", cells: [{ key: "more", span: columns.length, card: "value", content: moreFooter }] } : undefined}
      />
    </div>
  );
}

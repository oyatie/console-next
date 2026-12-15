// SPDX-License-Identifier: LicenseRef-Proprietary
import { useRef, type ReactNode } from "react";
import { t } from "@console/i18n";
import { fmtDate, fmtDateTime } from "@console/i18n/format";
import { Button } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { ChainStepper } from "../../../ui/chain-stepper/chain-stepper";
import { Chip } from "../../../ui/chip";
import { EmptyState } from "../../../ui/empty-state";
import { FlexibleColumns } from "../../../ui/flexible-columns/flexible-columns";
import { Table } from "../../../ui/table";
import type { ApprovalItem } from "../api";
import { SourceViewerLink } from "./source-viewer-link";
import s from "./approvals-page.module.css";

/** The list stays left; `record` is the selected document, shown beside it (one column with a back button at phone width). */
export function ApprovalInboxView({ items, sel, selected, record, onSelect, onClose, onFind, full, onFull, hasNext, loadingMore, onMore, emptyTitle }: {
  items: ApprovalItem[];
  sel?: string;
  /** The document for `sel`, or its list row until the document arrives: it titles the column. */
  selected?: ApprovalItem;
  record?: ReactNode;
  onSelect: (id: string) => void;
  onClose: () => void;
  onFind?: () => void;
  full?: boolean;
  onFull?: (on: boolean) => void;
  hasNext?: boolean;
  loadingMore?: boolean;
  onMore?: () => void;
  emptyTitle?: string;
}) {
  const rows = useRef<HTMLDivElement>(null);
  const list = <Card label={t("approvals.list")} flush>
    {items.length ? <div ref={rows} className={s.list}>
      <Table label={t("approvals.list")} rows={items} rowId={item => item.id} selected={sel} onSelect={onSelect} columns={[
        { header: t("approvals.field.documentNo"), card: "fact", fit: true, cell: item => <code className={s.secondary} title={item.document_no ?? "—"}>{item.document_no ?? "—"}</code> },
        { header: t("approvals.col.title"), card: "title", cell: item => {
          const effective = item.effective_date ? ` · ${t("approvals.row.effective", { date: fmtDate(item.effective_date) })}` : "";
          return <span className={s.title} title={`${item.title}${effective}`}>{item.title}{effective && <time dateTime={item.effective_date!}>{effective}</time>}</span>;
        } },
        { header: t("approvals.col.source"), card: "fact", fit: true, cell: item => <div className={s.secondary} title={item.source.label}>{item.source.label}</div> },
        { header: t("approvals.preview.route"), card: "fact", fit: true, cell: item => item.route.length
          ? <div className={`${s.secondary} ${s.route}`}><ChainStepper variant="chips" label={t("approvals.preview.route")} steps={item.route.map(step => ({ key: step.id, state: step.state, who: step.state === "current" ? [step.label, step.assignee].filter(Boolean).join(" · ") : step.assignee ?? step.label }))} /></div>
          : <div className={s.secondary}>—</div> },
        { header: t("approvals.col.requester"), card: "fact", fit: true, cell: item => {
          const name = item.requester?.name ?? "—";
          return <div className={s.secondary} title={name}>{name}</div>;
        } },
        { header: t("approvals.col.requestedAt"), card: "fact", fit: true, cell: item => <time className={`${s.secondary} num`} title={fmtDateTime(item.requested_at)} dateTime={item.requested_at}>{fmtDateTime(item.requested_at)}</time> },
        { header: t("approvals.col.status"), card: "status", fit: true, cell: item => <Chip tone={item.status.tone}>{item.status.label}</Chip> },
      ]} />
      {hasNext && <div className={s.more}><Button disabled={loadingMore} onClick={onMore}>{t("approvals.more")}</Button></div>}
    </div> : <EmptyState title={emptyTitle ?? t("approvals.empty.title")} reason={t("approvals.empty.reason")} />}
  </Card>;
  return <FlexibleColumns list={list} onSelect={onSelect} onFind={onFind} full={full} onFull={onFull} record={sel && {
    id: sel, label: t("approvals.document.title"), title: selected?.title ?? t("approvals.document.title"), crumb: selected?.document_no,
    expand: <SourceViewerLink viewer={selected?.viewer} />, onClose,
    returnFocus: () => {
      const row = document.querySelector<HTMLElement>(`[data-id="${CSS.escape(sel)}"]`) ?? rows.current?.querySelector<HTMLElement>("[data-id]");
      if (!row) onFind?.();
      return row;
    },
    children: <>
      {selected && <div className={s.meta}><Chip>{selected.source.label}</Chip><Chip tone={selected.status.tone}>{selected.status.label}</Chip></div>}
      {record}
    </>,
  }} />;
}

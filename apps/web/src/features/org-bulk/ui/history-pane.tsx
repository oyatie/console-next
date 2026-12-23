// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDate, fmtDateTime, fmtNumber } from "@console/i18n/format";
import { ORG_CHANGE_STATUS, actor, labeled } from "../../../lib/labels";
import { Button } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { KeyValue, type KeyValueItem } from "../../../ui/key-value/key-value";
import { PaneHead } from "../../../ui/pane-grid/pane-grid";
import { WorklistPadded, WorklistSection, WorklistSummaryHead } from "../../../ui/patterns/worklist-parts";
import { byCompany, undoFirst, type FeedRow } from "../domain/feed";
import { headline, historyMode, someNames, undoEffect } from "../present";
import { UndoPeople } from "./undo-batch";

/** The open row: what it recorded, per company, and what undoing it would do or what has to go first. */
export function HistoryPane({ row, rows, entities, onSelect }: { row: FeedRow; rows: readonly FeedRow[]; entities: Parameters<typeof byCompany>[1]; onSelect: (id: string) => void }) {
  const block = "block" in row.undo ? row.undo.block : undefined;
  const first = undoFirst(row, rows);
  const at = byCompany(row.unitIds ?? [], entities);
  const placed: KeyValueItem[] = [
    ...at.companies.map(c => ({ key: c.id, label: c.name, value: t("orgHistory.pane.companyUnits", { count: c.units.length, names: someNames(c.units) }) })),
    ...(at.gone && row.unitIds ? [{ key: "gone", label: t("orgHistory.pane.gone"), value: t("orgHistory.target.departments", { count: at.gone }) }] : []),
  ];
  const c = row.change;
  const status = c && labeled(ORG_CHANGE_STATUS, c.status);
  const facts: KeyValueItem[] = c ? [
    { key: "code", label: t("orgChange.list.col.code"), value: <Link to="/org/changes/$id" params={{ id: c.id }} className="code">{c.code}</Link> },
    { key: "effective", label: t("orgChange.date"), value: fmtDate(c.effectiveDate) },
    { key: "drafter", label: t("orgChange.list.col.drafter"), value: actor(row.actor?.name) },
    { key: "headcount", label: t("orgChange.headcount"), value: fmtNumber(c.headcount) },
  ] : [
    { key: "recorded", label: t("orgHistory.pane.recorded"), value: <>{fmtDateTime(row.at)} · {actor(row.actor?.name)}</> },
    { key: "mode", label: t("orgHistory.pane.mode"), value: historyMode(row) },
  ];
  return (
    <div id="history-batch" tabIndex={-1}>
      <WorklistSummaryHead
        kicker={t(`orgHistory.filter.source.${row.source}`)}
        title={headline(row, rows)}
        status={status ? <Chip tone={status.tone}>{status.label}</Chip> : <Chip tone={block ? "neutral" : "ok"}>{t(block ? `orgHistory.block.${block}` : "orgHistory.can")}</Chip>}
      />
      <WorklistSection padded><KeyValue density="dense" readOnly items={facts} /></WorklistSection>
      {placed.length > 0 && <WorklistSection>
        <PaneHead level={3} title={t("orgHistory.pane.companies")} meta={t("orgHistory.target.departments", { count: row.count })} />
        <WorklistPadded><KeyValue density="dense" readOnly items={placed} /></WorklistPadded>
      </WorklistSection>}
      {row.source === "entity" && row.units.length > 0 && <WorklistSection>
        <PaneHead level={3} title={t("orgHistory.pane.records")} meta={t("orgHistory.target.records", { count: row.count })} />
        <WorklistPadded>{row.units.join(", ")}</WorklistPadded>
      </WorklistSection>}
      {"batchId" in row.undo && <WorklistSection>
        <PaneHead level={3} title={t("orgHistory.pane.effect")} />
        <WorklistPadded>{undoEffect(row)}<br /><UndoPeople source={row.source} batchId={row.undo.batchId} /></WorklistPadded>
      </WorklistSection>}
      {first && <WorklistSection padded>
        <Button size="sm" onClick={() => onSelect(first.id)}>{t("orgHistory.pane.first", { what: headline(first, rows) })}</Button>
      </WorklistSection>}
    </div>
  );
}

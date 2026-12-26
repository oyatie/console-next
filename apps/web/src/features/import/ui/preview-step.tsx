// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState, type ReactNode } from "react";
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { PeriodStepper } from "../../../ui/period-stepper/period-stepper";
import { Table } from "../../../ui/table";
import { Card } from "../../../ui/card/card";
import { dryRun, rowLimitOf, runExpired } from "../api";
import type { ImportColumn, ImportDryRun, ImportPreview } from "../domain/contract";
import { exitsChanged } from "../domain/exit-columns";
import { sheetsToMap, type Mapping } from "../domain/mapping";
import { type Picks } from "../domain/steps";
import { lastMonth, monthPeriod, periodMissing } from "../domain/period";
import { classLabel, fieldLabel, importError, sourceLabel } from "../present";
import { IMPORT_CLASSIFICATION, labeled } from "../../../lib/labels";
import { ColumnLabel } from "./column-label";
import { ReadButton } from "./read-button";
import { SheetsPanel } from "./sheets-panel";
import { useExpiry } from "./use-expiry";
import s from "./import.module.css";

type Sample = ImportPreview["sample_rows"][number];
/** A sample cell as text: the server sends JSON values (numbers and dates included), masked where it must. */
const cell = (v: unknown) => (v == null ? "" : typeof v === "object" ? JSON.stringify(v) : String(v));

export type PreviewConsoleParts = {
  body: ReactNode;
  aside: ReactNode;
  notice: ReactNode;
  actions: ReactNode;
};

/**
 * How the server read the workbook: each sheet's header row and columns (set them where it could not tell), what
 * each column becomes, and sample rows; then the dry run. A sheet still to map keeps the dry run closed, with why.
 */
export function PreviewStep({ preview, picks, mapping, rereading, remapError, signal, onRemap, onAnswer, onReread, onPeriod, onDryRun, onExpired, onRestart, restartLabel = t("import.otherFile"), consoleShell }: {
  preview: ImportPreview;
  picks: Picks;
  mapping: Mapping;
  rereading: boolean;
  remapError?: unknown;
  /** Ends the check when the user leaves this page. */
  signal?: AbortSignal;
  onRemap: (m: Mapping) => void;
  /** An exit column was answered: kept in the mapping for the next reading. */
  onAnswer: (m: Mapping) => void;
  /** Reads the file again with the mapping as it stands. */
  onReread: () => Promise<ImportPreview>;
  /** Reads the file again with the pay period its days and hours worked belong to. */
  onPeriod?: (period: { start: string; end: string }) => void;
  onDryRun: (d: ImportDryRun) => void;
  onExpired: () => void;
  onRestart: () => void;
  /** What going back to the start says: another file, or the sheet the rows were typed into. */
  restartLabel?: string;
  consoleShell?: (parts: PreviewConsoleParts) => ReactNode;
}) {
  const dry = useCommand({ run: (runId: string) => dryRun(runId, picks, signal), onSuccess: onDryRun });
  // The rows come from the answers on screen: one changed since the file was read has it read again first. A reading that
  // fails is said, and sent again, with the sheets; what an earlier check was refused for goes.
  const check = async () => {
    dry.reset();
    const read = exitsChanged(preview.sheets, mapping) ? await onReread().catch(() => null) : preview;
    if (read) dry.mutate(read.run_id);
  };
  const shown = preview.columns.filter((c) => c.preview_allowed);
  const toMap = sheetsToMap(preview.sheets).length;
  const unmapped = sheetsToMap(preview.sheets).filter((x) => !x.needs_confirmation).length;
  const reason =
    unmapped > 0 ? t("import.block.sheets", { count: unmapped })
    : toMap > 0 ? t("import.block.confirmation", { count: toMap })
    // r3:hire-18: rows held by a skipped sheet are not "no named rows"; the sheet is named with its way back.
    : preview.candidate_rows === 0 && preview.sheets.some((x) => x.status === "skipped") ? t("import.block.skipped", { names: preview.sheets.filter((x) => x.status === "skipped").map((x) => x.name).join(", ") })
    : preview.candidate_rows === 0 ? t("import.block.empty")
    : null;
  useExpiry(dry.error, onExpired);
  // How each column was matched, from the sheet that read it: by its letter, since a header can repeat (a run read
  // before columns carried a letter: by its header).
  const read = (c: ImportColumn) => preview.sheets.flatMap((x) => x.columns ?? []).find((x) => (c.column == null || x.column === c.column) && x.label.trim() === c.source_header);
  const summaryStats = toMap === 0 && (
    <section className="card">
      <div className="stats">
        <div className="stat"><span className="stat__label">{t("import.stat.preserved")}</span><span className="stat__value num">{fmtNumber(preview.preserved_rows)}</span></div>
        <div className="stat"><span className="stat__label">{t("import.stat.sealed")}</span><span className="stat__value num">{fmtNumber(preview.sealed_identities)}</span></div>
      </div>
    </section>
  );
  const [period, setPeriod] = useState(lastMonth);
  const periodCard = onPeriod && periodMissing(preview) && (
    <Card titleId="import-period" title={t("importReview.reason.work_period_missing")}>
      <div className={s.periodRow}>
        <PeriodStepper unit="month" variant="boxed" label={t("import.period.label")} value={period.start.slice(0, 7)} onChange={(month) => setPeriod(monthPeriod(month))} />
        <ReadButton busy={rereading} onClick={() => onPeriod({ start: period.start, end: period.end })}>{t("import.period.reread")}</ReadButton>
      </div>
    </Card>
  );
  // The sheets to map come first and the order card stands in the aside from the start: what a mapping brings (the
  // period to read, the counts, the sample rows, the column links) lands below or beside them, never above, so the next
  // sheet's controls stay put.
  const mainPane = (
    <div className={s.pane}>
      <SheetsPanel preview={preview} mapping={mapping} busy={rereading || dry.isPending} remapError={remapError} onRemap={onRemap} onAnswer={onAnswer} />
      {periodCard}
      {summaryStats}
      {preview.sample_rows.length > 0 && (
        <Card titleId="import-samples" title={t("import.samples")}>
          {/* A wide sheet's cells wrap inside the pane: nothing scrolls sideways out of the keyboard's reach. */}
          <div className={s.wrapCells}>
            <Table
              label={t("import.samples")}
              mobileLayout={consoleShell ? "compact" : "cards"}
              rows={preview.sample_rows}
              rowId={(r) => `${r.source_sheet}:${r.source_row}`}
              columns={[
                { header: t("import.col.sheetRow"), cell: (r) => <span className="num">{r.source_sheet} · {r.source_row}</span>, fit: true },
                ...shown.map((c) => ({ header: [c.column ?? read(c)?.column, c.source_header].filter(Boolean).join(" "), cell: (r: Sample) => cell(r.values[c.normalized_header]) })),
              ]}
            />
          </div>
        </Card>
      )}
    </div>
  );
  const orderCard = (
    <Card titleId="import-order" title={t("import.order.title")}>
      <ol className={s.order}>
        {(["number", "rrn", "name"] as const).map((k, i) => <li key={k}><Chip>{i + 1}</Chip> <b>{t(`import.order.${k}`)}</b></li>)}
      </ol>
    </Card>
  );
  const columnsCard = preview.columns.length > 0 ? (
    <Card titleId="import-cols" title={t("import.columnsCount", { count: preview.columns.length })}>
      <Table
        label={t("import.columns")}
        mobileLayout={consoleShell ? "compact" : "cards"}
        rows={preview.columns}
        rowId={(c) => c.normalized_header}
        columns={[
          { header: t("import.col.letter"), cell: (c) => <span className="code">{c.column ?? read(c)?.column ?? ""}</span>, fit: true },
          { header: t("import.col.source"), cell: (c) => <ColumnLabel label={c.source_header} hidden={c.hidden} /> },
          { header: t("import.col.target"), cell: (c) => c.target ? <b>{fieldLabel(c.target)}</b> : t("import.col.notImported") },
          { header: t("import.col.how"), cell: (c) => (read(c)?.source ? <Chip tone="neutral">{sourceLabel(read(c)!.source)}</Chip> : null), fit: true },
          { header: t("import.col.classification"), cell: (c) => <Chip tone={labeled(IMPORT_CLASSIFICATION, c.classification).tone}>{c.classification === "restricted" && c.target ? t("import.class.restrictedKept") : classLabel(c.classification)}</Chip>, fit: true },
        ]}
      />
    </Card>
  ) : null;
  const notice = !runExpired(dry.error) ? (
    <CommandError error={dry.error} own={(code) => (rowLimitOf(dry.error) ? t("import.error.rowLimit", rowLimitOf(dry.error)!) : importError(code))} />
  ) : null;
  const actionButtons = (
    <>
      <Button onClick={() => onRestart()}>{restartLabel}</Button>
      {reason ? (
        <DisabledReason control={(p) => <Button {...p} variant="primary">{t("import.dryRun")}</Button>} reason={reason} />
      ) : (
        <Button variant="primary" disabled={dry.isPending || rereading} onClick={() => void check()}>{t("import.dryRun")}</Button>
      )}
    </>
  );
  if (consoleShell) {
    return (
      <>
        {consoleShell({
          body: mainPane,
          aside: <>{orderCard}{columnsCard}</>,
          notice,
          actions: actionButtons,
        })}
      </>
    );
  }
  return (
    <>
      {/* The workspace (spec E7-columns): the file as read on the left, the column links on the right. */}
      <div className={s.workspace}>
        {mainPane}
        <div className={s.pane}>{orderCard}{columnsCard}</div>
      </div>
      {notice}
      <div className="form__actions">
        {actionButtons}
      </div>
    </>
  );
}

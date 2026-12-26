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
import { sheetsToMap, type Mapping } from "../domain/mapping";
import { type Picks } from "../domain/steps";
import { lastMonth, monthPeriod, periodMissing } from "../domain/period";
import { classLabel, fieldLabel, importError, sourceLabel } from "../present";
import { IMPORT_CLASSIFICATION, labeled } from "../../../lib/labels";
import { ColumnLabel } from "./column-label";
import { ReadButton } from "./read-button";
import { SheetsPanel } from "./sheets-panel";
import { useExpiry } from "./use-expiry";
import { Reading, useSheetAnswers } from "./use-sheet-answers";
import s from "./import.module.css";

type Sample = ImportPreview["sample_rows"][number];
/** A sample cell as text: the server sends JSON values (numbers and dates included), masked where it must. */
const cell = (v: unknown) => (v == null ? "" : typeof v === "object" ? JSON.stringify(v) : String(v));

/** What happened comes into view once, as it appears: on a phone the bar that holds it is not docked. */
const intoView = (el: HTMLElement | null) => el?.scrollIntoView({ block: "nearest" });

/** Why the rows of a reading cannot be checked yet, or nothing. */
function blocked({ sheets, candidate_rows }: ImportPreview): string | null {
  const toMap = sheetsToMap(sheets);
  const unmapped = toMap.filter((x) => !x.needs_confirmation).length;
  const skipped = sheets.filter((x) => x.status === "skipped");
  return unmapped > 0 ? t("import.block.sheets", { count: unmapped })
    : toMap.length > 0 ? t("import.block.confirmation", { count: toMap.length })
    : candidate_rows > 0 ? null
    // Rows held by a skipped sheet are not "no named rows"; the sheet is named with its way back.
    : skipped.length > 0 ? t("import.block.skipped", { names: skipped.map((x) => x.name).join(", ") })
    : t("import.block.empty");
}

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
export function PreviewStep({ preview, picks, mapping, rereading, reading = rereading, remapError, signal, onAnswer, onReread, onCurrent, onPeriod, onDryRun, onExpired, onRestart, restartLabel = t("import.otherFile"), consoleShell }: {
  preview: ImportPreview;
  picks: Picks;
  mapping: Mapping;
  /** The file is to be read again and the answer is not known yet: nothing on the page changes. */
  rereading: boolean;
  /** The request is under way. After a lost one the page waits, and nothing is read. */
  reading?: boolean;
  remapError?: unknown;
  /** Ends the check when the user leaves this page. */
  signal?: AbortSignal;
  /** An exit column was answered: kept in the mapping for the next reading. */
  onAnswer: (m: Mapping) => void;
  /** Reads the file again with this mapping. */
  onReread: (m: Mapping) => Promise<ImportPreview>;
  /** Nothing is left to read: what the last reading was refused for no longer matters. */
  onCurrent?: () => void;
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
  const busy = rereading || dry.isPending;
  const answers = useSheetAnswers(preview, mapping, onReread);
  // The rows come from the answers on screen: any changed since the file was read has it read again first. What an earlier
  // check was refused for goes. A reading that asks something is not checked: it stands on the page.
  const check = () => {
    dry.reset();
    const read = answers.settled();
    if (read === preview) onCurrent?.();
    void Promise.resolve(read).then((p) => { if (p && blocked(p) === null) dry.mutate(p.run_id); });
    return read instanceof Promise;
  };
  const shown = preview.columns.filter((c) => c.preview_allowed);
  const toMap = sheetsToMap(preview.sheets).length;
  const reason = blocked(preview);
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
        <ReadButton busy={busy} onClick={() => onPeriod({ start: period.start, end: period.end })}>{t("import.period.reread")}</ReadButton>
      </div>
    </Card>
  );
  // The sheets to map come first and the order card stands in the aside from the start: what a mapping brings (the
  // period to read, the counts, the sample rows, the column links) lands below or beside them, never above, so the next
  // sheet's controls stay put.
  const mainPane = (
    <div className={s.pane}>
      <SheetsPanel preview={preview} mapping={mapping} busy={busy} answers={answers} onAnswer={onAnswer} />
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
  // Beside the check, whichever sheet's button was pressed.
  const refused = dry.error != null && !runExpired(dry.error);
  const notice = remapError != null || refused ? (
    <div>
      {remapError != null && <div ref={intoView}><CommandError error={remapError} own={importError} /></div>}
      {refused && <div ref={intoView}><CommandError error={dry.error} own={(code) => (rowLimitOf(dry.error) ? t("import.error.rowLimit", rowLimitOf(dry.error)!) : importError(code))} /></div>}
    </div>
  ) : null;
  const actionButtons = (
    <>
      <Button onClick={() => onRestart()}>{restartLabel}</Button>
      {reason ? (
        <DisabledReason control={(p) => <Button {...p} variant="primary">{t("import.dryRun")}</Button>} reason={reason} />
      ) : (
        <ReadButton variant="primary" busy={busy} onClick={check}>{t("import.dryRun")}</ReadButton>
      )}
    </>
  );
  if (consoleShell) {
    return (
      <Reading value={reading}>
        {consoleShell({
          body: mainPane,
          aside: <>{orderCard}{columnsCard}</>,
          notice,
          actions: actionButtons,
        })}
      </Reading>
    );
  }
  return (
    <Reading value={reading}>
      {/* The workspace (spec E7-columns): the file as read on the left, the column links on the right. */}
      <div className={s.workspace}>
        {mainPane}
        <div className={s.pane}>{orderCard}{columnsCard}</div>
      </div>
      {notice}
      <div className="form__actions">
        {actionButtons}
      </div>
    </Reading>
  );
}

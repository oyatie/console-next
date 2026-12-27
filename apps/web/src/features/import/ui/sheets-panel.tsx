import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { Table } from "../../../ui/table";
import type { ImportPreview, ImportSheet } from "../domain/contract";
import { draftOf, sheetsToMap, type Answers, type Draft, type Mapping } from "../domain/mapping";
import { columnFieldId, fieldLabel, sourceLabel } from "../present";
import { ColumnLabel } from "./column-label";
import { IMPORT_SHEET_STATUS, labeled } from "../../../lib/labels";
import { EnumValue } from "../../../ui/enum-value";
import { ExitColumns } from "./exit-columns";
import { ReadButton } from "./read-button";
import { SavedSheets } from "./saved-sheets";
import { SheetEditor } from "./sheet-editor";
import { headingId, type useSheetAnswers } from "./use-sheet-answers";
import css from "./import.module.css";

/**
 * Every sheet of the workbook as the server read it: its status, header row and what each column became (and whether
 * the built-in labels, the tenant's memory or the operator said so). A sheet whose header it could not find is
 * opened for mapping at once; any sheet can be remapped or skipped. Saving reads the same file again.
 *
 * A sheet stands as the last reading has it, under what a person answered since, in its columns or beside the button.
 * Nothing is answered or opened while the file is read.
 */
export function SheetsPanel({ preview, mapping, busy, answers, onAnswer }: {
  preview: ImportPreview;
  mapping: Mapping;
  busy: boolean;
  answers: ReturnType<typeof useSheetAnswers>;
  /** An exit column was answered: kept in the mapping for the next reading. */
  onAnswer: (m: Mapping) => void;
}) {
  const { open, draft, confirm } = answers;
  const needsMapping = preview.sheets.filter((s) => s.status === "needs_mapping" && !s.needs_confirmation).length;
  return (
    <section className="card" aria-labelledby="import-sheets">
      <div className="section-head">
        <h2 id="import-sheets" className="toolbar__title" tabIndex={-1}>{t("importSheet.title", { count: preview.sheets.length })}</h2>
      </div>
      {needsMapping > 0 && <p className={`muted ${css.inset}`}>{t("importSheet.needs", { count: needsMapping })}</p>}
      <ExitColumns key={preview.run_id} sheets={preview.sheets} mapping={mapping} busy={busy} onAnswer={onAnswer} />
      <SavedSheets sheets={preview.sheets} mapping={mapping} busy={busy} draft={draft} onAnswer={answers.answer} onConfirm={confirm}
        onColumns={(name, column) => answers.show(name, column ? columnFieldId(name, column) : headingId(name))} />
      {preview.sheets.map((s) => (
        <SheetRow key={s.name} s={s} d={draft(s)} changed={answers.changed.includes(s)} open={open === s.name} busy={busy} targets={preview.available_targets} onOpen={() => answers.setOpen(open === s.name ? null : s.name)} onAnswer={(a) => answers.answer(s, a)} onSave={() => confirm([s])} onUnskip={() => answers.unskip(s)} />
      ))}
    </section>
  );
}

function SheetRow({ s: sh, d, changed, open, busy, targets, onOpen, onAnswer, onSave, onUnskip }: {
  s: ImportSheet;
  d: Draft;
  changed: boolean;
  open: boolean;
  busy: boolean;
  targets: readonly string[];
  onOpen: () => void;
  onAnswer: (a: Answers) => void;
  onSave: () => void;
  onUnskip: () => void;
}) {
  const remembered = sh.status === "skipped" && sh.source === "remembered";
  // The form's own example sheet, with people typed on it.
  const readable = remembered || (sh.status === "skipped" && sh.source === "form");
  // A sheet that waits is sent as it stands here; one that was read shows what it was read with.
  const mapped = (sheetsToMap([sh]).length > 0 ? d : draftOf(sh)).columns.filter((c) => c.target);
  const title = t("importSheet.sheet", { name: sh.name });
  return (
    <section className={css.sheet} aria-label={title}>
      <div className={`toolbar ${css.sheetHead}`}>
        <h3 id={headingId(sh.name)} className="toolbar__title" tabIndex={-1}>{title}</h3>
        {remembered ? <Chip tone={labeled(IMPORT_SHEET_STATUS, sh.status).tone}>{t("importSheet.status.remembered")}</Chip> : <EnumValue e={IMPORT_SHEET_STATUS} value={sh.needs_confirmation ? "needs_confirmation" : sh.status} />}
        {changed && !open && <Chip tone="warn">{t("importSheet.status.changed")}</Chip>}
        <span className="muted num">{t("importSheet.rows", { count: sh.rows })}</span>
        {sh.header_row != null && <span className="muted num">{t("importSheet.headerRow", { row: sh.header_row })}</span>}
        {readable && <ReadButton variant="primary" busy={busy} onClick={onUnskip}>{t("importSheet.unskip", { name: sh.name })}</ReadButton>}
        <Button aria-expanded={open} pending={busy} onClick={onOpen}>{t(sheetsToMap([sh]).length > 0 ? "importSheet.map" : "importSheet.remap", { name: sh.name })}</Button>
      </div>
      {!open && mapped.length > 0 && (
        <Table
          label={t("importSheet.columns", { name: sh.name })}
          rows={mapped}
          rowId={(c) => c.column}
          columns={[
            { header: t("importSheet.col.column"), cell: (c) => <span className="code">{c.column}</span>, fit: true },
            { header: t("importSheet.col.label"), cell: (c) => <ColumnLabel label={c.label} hidden={c.hidden} /> },
            { header: t("importSheet.col.target"), cell: (c) => fieldLabel(c.target!) },
            { header: t("importSheet.col.source"), cell: (c) => <Chip tone={c.source === "catalog" ? "neutral" : "info"}>{sourceLabel(c.source!)}</Chip>, fit: true },
          ]}
        />
      )}
      {!open && sh.status === "empty" && <p className={`muted ${css.inset}`}>{t("importSheet.empty")}</p>}
      {open && <div className={css.edge}><SheetEditor sheet={sh} draft={d} targets={targets} busy={busy} onAnswer={onAnswer} onSave={onSave} /></div>}
    </section>
  );
}

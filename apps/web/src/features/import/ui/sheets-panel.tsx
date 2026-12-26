import { useState } from "react";
import { t } from "@console/i18n";
import { focusSoon } from "../../../lib/react/announce";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { Table } from "../../../ui/table";
import type { ImportPreview, ImportSheet } from "../domain/contract";
import { answer, confirmingSaved, draftOf, sheetsToMap, unsentAfter, type Answers, type Draft, type Mapping, type Unsent } from "../domain/mapping";
import { columnFieldId, fieldLabel, importError, sourceLabel } from "../present";
import { ColumnLabel } from "./column-label";
import { IMPORT_SHEET_STATUS, labeled } from "../../../lib/labels";
import { EnumValue } from "../../../ui/enum-value";
import { ExitColumns } from "./exit-columns";
import { SavedSheets } from "./saved-sheets";
import { SheetEditor } from "./sheet-editor";
import css from "./import.module.css";

const headingId = (sheet: string) => `import-sheet-${encodeURIComponent(sheet)}`;

/**
 * Every sheet of the workbook as the server read it: its status, header row and what each column became (and whether
 * the built-in labels, the tenant's memory or the operator said so). A sheet whose header it could not find is
 * opened for mapping at once; any sheet can be remapped or skipped. Saving reads the same file again.
 *
 * A sheet stands as the last reading has it, under what a person answered since, in its columns or beside the button. An
 * answer stays until a reading was made with it, whichever sheet is opened or saved and whenever the reading comes. It is
 * not kept in the mapping before that: the server takes a sheet for confirmed once the mapping names every column that has
 * a field.
 */
export function SheetsPanel({ preview, mapping, busy, remapError, onRemap, onAnswer }: {
  preview: ImportPreview;
  mapping: Mapping;
  busy: boolean;
  remapError?: unknown;
  onRemap: (m: Mapping) => void;
  /** An exit column was answered: kept in the mapping for the next reading. */
  onAnswer: (m: Mapping) => void;
}) {
  const waiting = () => sheetsToMap(preview.sheets)[0]?.name ?? null;
  const [open, setOpen] = useState(waiting);
  const [unsent, setUnsent] = useState<Unsent>(new Map());
  const [run, setRun] = useState(preview.run_id);
  if (run !== preview.run_id) {
    setRun(preview.run_id);
    const left = unsentAfter(unsent, mapping);
    setUnsent(left);
    // A sheet that was read has no line beside the button any more: an answer that this reading missed shows in its columns.
    const missed = preview.sheets.find((s) => s.status === "mapped" ? left.has(s.name) : s.status === "skipped" && left.get(s.name)?.skip === false);
    const answering = sheetsToMap(preview.sheets).find((s) => s.name === open && left.has(s.name));
    setOpen((missed ?? answering)?.name ?? waiting);
  }
  const draft = (s: ImportSheet) => draftOf(s, mapping[s.name], unsent.get(s.name));
  const onAnswerFor = (s: ImportSheet, a: Answers) => setUnsent((all) => new Map(all).set(s.name, answer(all.get(s.name), a)));
  const confirm = (sheets: readonly ImportSheet[]) => onRemap(confirmingSaved(mapping, sheets, unsent));
  // r3:hire-18: a sheet skipped because an earlier import skipped it is read this time, in place.
  const unskip = (s: ImportSheet) => (onAnswerFor(s, { skip: false }), onRemap({ ...mapping, [s.name]: { skip: false } }));
  const needsMapping = preview.sheets.filter((s) => s.status === "needs_mapping" && !s.needs_confirmation).length;
  return (
    <section className="card" aria-labelledby="import-sheets">
      <div className="section-head">
        <h2 id="import-sheets" className="toolbar__title" tabIndex={-1}>{t("importSheet.title", { count: preview.sheets.length })}</h2>
      </div>
      {needsMapping > 0 && <p className={`muted ${css.inset}`}>{t("importSheet.needs", { count: needsMapping })}</p>}
      <ExitColumns key={preview.run_id} sheets={preview.sheets} mapping={mapping} busy={busy} onAnswer={onAnswer} />
      <SavedSheets sheets={preview.sheets} mapping={mapping} busy={busy} draft={draft} onAnswer={onAnswerFor} onConfirm={confirm} onColumns={(name, column) => {
        setOpen(name);
        focusSoon(column ? columnFieldId(name, column) : headingId(name));
      }} />
      <CommandError error={remapError} own={importError} />
      {preview.sheets.map((s) => (
        <SheetRow key={s.name} s={s} d={draft(s)} open={open === s.name} busy={busy} targets={preview.available_targets} onOpen={() => setOpen(open === s.name ? null : s.name)} onAnswer={(a) => onAnswerFor(s, a)} onSave={() => confirm([s])} onUnskip={() => unskip(s)} />
      ))}
    </section>
  );
}

function SheetRow({ s: sh, d, open, busy, targets, onOpen, onAnswer, onSave, onUnskip }: {
  s: ImportSheet;
  d: Draft;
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
        <span className="muted num">{t("importSheet.rows", { count: sh.rows })}</span>
        {sh.header_row != null && <span className="muted num">{t("importSheet.headerRow", { row: sh.header_row })}</span>}
        {readable && <Button variant="primary" disabled={busy} onClick={onUnskip}>{t("importSheet.unskip", { name: sh.name })}</Button>}
        <Button aria-expanded={open} onClick={onOpen}>{t(sheetsToMap([sh]).length > 0 ? "importSheet.map" : "importSheet.remap", { name: sh.name })}</Button>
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

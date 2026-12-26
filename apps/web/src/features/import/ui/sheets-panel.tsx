import { useState } from "react";
import { t } from "@console/i18n";
import { focusSoon } from "../../../lib/react/announce";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { Table } from "../../../ui/table";
import type { ImportPreview, ImportSheet } from "../domain/contract";
import { confirmingSaved, draftIn, draftOf, sheetsToMap, type Draft, type Drafts, type Mapping } from "../domain/mapping";
import { fieldLabel, importError, sourceLabel } from "../present";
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
 * What is chosen for a sheet is one draft, whether in its columns or beside the button, and stays while the page is open:
 * another sheet opened, or another reading of the file, takes nothing from it until it was sent itself. It is not kept in
 * the mapping, which the server takes for a person's confirmation once it names every column that has a field.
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
  const [drafts, setDrafts] = useState<Drafts>(new Map());
  const [run, setRun] = useState(preview.run_id);
  const [sent, setSent] = useState<{ mapping: Mapping; sheets: readonly string[] }>({ mapping: {}, sheets: [] });
  if (run !== preview.run_id) {
    setRun(preview.run_id);
    setOpen(waiting);
    // The drafts that this reading was made with are done with.
    setDrafts(new Map([...drafts].filter(([name]) => !(sent.sheets.includes(name) && sent.mapping[name] === mapping[name]))));
  }
  const draft = (s: ImportSheet) => draftIn(drafts, s, mapping);
  const onDraft = (s: ImportSheet, d: Draft) => setDrafts((all) => new Map(all).set(s.name, d));
  const send = (next: Mapping, sheets: readonly string[]) => (setSent({ mapping: next, sheets }), onRemap(next));
  const confirm = (sheets: readonly ImportSheet[]) => send(confirmingSaved(mapping, sheets, drafts), sheets.map((s) => s.name));
  // r3:hire-18: a sheet skipped because an earlier import skipped it is read this time, in place.
  const unskip = (name: string) => send({ ...mapping, [name]: { skip: false } }, [name]);
  const needsMapping = preview.sheets.filter((s) => s.status === "needs_mapping" && !s.needs_confirmation).length;
  const needsConfirmation = preview.sheets.filter((s) => s.needs_confirmation).length;
  return (
    <section className="card" aria-labelledby="import-sheets">
      <div className="section-head">
        <h2 id="import-sheets" className="toolbar__title" tabIndex={-1}>{t("importSheet.title", { count: preview.sheets.length })}</h2>
      </div>
      {(needsMapping > 0 || needsConfirmation > 0) && <p className={`muted ${css.inset}`}>{t(needsMapping > 0 ? "importSheet.needs" : "importSheet.confirmation", { count: needsMapping || needsConfirmation })}</p>}
      <ExitColumns key={preview.run_id} sheets={preview.sheets} mapping={mapping} busy={busy} onAnswer={onAnswer} />
      <SavedSheets sheets={preview.sheets} mapping={mapping} busy={busy} draft={draft} onDraft={onDraft} onConfirm={confirm} onColumns={(name) => {
        setOpen(name);
        focusSoon(headingId(name));
      }} />
      <CommandError error={remapError} own={importError} />
      {preview.sheets.map((s) => (
        <SheetRow key={s.name} s={s} d={draft(s)} open={open === s.name} busy={busy} targets={preview.available_targets} onOpen={() => setOpen(open === s.name ? null : s.name)} onDraft={(d) => onDraft(s, d)} onSave={() => confirm([s])} onUnskip={() => unskip(s.name)} />
      ))}
    </section>
  );
}

function SheetRow({ s: sh, d, open, busy, targets, onOpen, onDraft, onSave, onUnskip }: {
  s: ImportSheet;
  d: Draft;
  open: boolean;
  busy: boolean;
  targets: readonly string[];
  onOpen: () => void;
  onDraft: (d: Draft) => void;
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
      {open && <div className={css.edge}><SheetEditor sheet={sh} draft={d} targets={targets} busy={busy} onDraft={onDraft} onSave={onSave} /></div>}
    </section>
  );
}

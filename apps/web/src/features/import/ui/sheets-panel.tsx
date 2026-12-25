import { useState } from "react";
import { t } from "@console/i18n";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { Table } from "../../../ui/table";
import { Toolbar } from "../../../ui/toolbar/toolbar";
import type { ImportPreview, ImportSheet } from "../domain/contract";
import { givenExits, withExitAnswers, type ExitAnswers } from "../domain/exit-columns";
import { confirmingSaved, savedMappingSheets, sheetMapping, sheetsToMap, type Draft, type Mapping, type SheetMapping } from "../domain/mapping";
import { fieldLabel, importError, sourceLabel } from "../present";
import { ColumnLabel } from "./column-label";
import { IMPORT_SHEET_STATUS, labeled } from "../../../lib/labels";
import { EnumValue } from "../../../ui/enum-value";
import { ExitColumns } from "./exit-columns";
import { SheetEditor } from "./sheet-editor";
import css from "./import.module.css";

/**
 * Every sheet of the workbook as the server read it: its status, header row and what each column became (and whether
 * the built-in labels, the tenant's memory or the operator said so). A sheet whose header it could not find is
 * opened for mapping at once; any sheet can be remapped or skipped. Saving reads the same file again.
 */
export function SheetsPanel({ preview, mapping, busy, remapError, onRemap }: { preview: ImportPreview; mapping: Mapping; busy: boolean; remapError?: unknown; onRemap: (m: Mapping) => void }) {
  const [open, setOpen] = useState<string | null>(() => sheetsToMap(preview.sheets)[0]?.name ?? null);
  // The answers go along with whatever reads the file again, so answering never drops a sheet's unsaved mapping.
  const [exits, setExits] = useState<ExitAnswers>(() => givenExits(preview.sheets));
  const remap = (m: Mapping) => onRemap(withExitAnswers(m, preview.sheets, exits));
  const save = (name: string, d: Draft) => remap({ ...mapping, [name]: sheetMapping(d) });
  // r3:hire-18: a sheet skipped because an earlier import skipped it is read this time, in place.
  const unskip = (name: string) => remap({ ...mapping, [name]: { skip: false } });
  const needsMapping = preview.sheets.filter((s) => s.status === "needs_mapping" && !s.needs_confirmation).length;
  const needsConfirmation = preview.sheets.filter((s) => s.needs_confirmation).length;
  const saved = savedMappingSheets(preview.sheets, exits);
  return (
    <section className="card" aria-labelledby="import-sheets">
      <div className="section-head">
        <h2 id="import-sheets" className="toolbar__title" tabIndex={-1}>{t("importSheet.title", { count: preview.sheets.length })}</h2>
      </div>
      {(needsMapping > 0 || needsConfirmation > 0) && <p className={`muted ${css.inset}`}>{t(needsMapping > 0 ? "importSheet.needs" : "importSheet.confirmation", { count: needsMapping || needsConfirmation })}</p>}
      <ExitColumns sheets={preview.sheets} answers={exits} onAnswer={setExits} />
      {saved.length > 0 && (
        <div className={css.inset}>
          <Toolbar>
            <Button variant="primary" disabled={busy} aria-describedby="import-sheets-saved" onClick={() => remap(confirmingSaved(mapping, saved))}>
              {t("importSheet.confirmSaved", { count: saved.length })}
            </Button>
            <ul id="import-sheets-saved" aria-label={t("importSheet.confirmSaved.list")}>
              {saved.map((s) => <li key={s.name}>{t("importSheet.confirmSaved.item", { name: s.name, count: (s.columns ?? []).filter((c) => c.target).length })}</li>)}
            </ul>
          </Toolbar>
        </div>
      )}
      <CommandError error={remapError} own={importError} />
      {preview.sheets.map((s) => (
        <SheetRow key={s.name} s={s} held={mapping[s.name]} open={open === s.name} busy={busy} targets={preview.available_targets} onOpen={() => setOpen(open === s.name ? null : s.name)} onSave={(d) => save(s.name, d)} onUnskip={() => unskip(s.name)} />
      ))}
    </section>
  );
}

function SheetRow({ s: sh, held, open, busy, targets, onOpen, onSave, onUnskip }: {
  s: ImportSheet;
  held?: SheetMapping;
  open: boolean;
  busy: boolean;
  targets: readonly string[];
  onOpen: () => void;
  onSave: (d: Draft) => void;
  onUnskip: () => void;
}) {
  const remembered = sh.status === "skipped" && sh.source === "remembered";
  // The form's own example sheet, with people typed on it.
  const readable = remembered || (sh.status === "skipped" && sh.source === "form");
  const mapped = (sh.columns ?? []).filter((c) => c.target);
  const title = t("importSheet.sheet", { name: sh.name });
  return (
    <section className={css.sheet} aria-label={title}>
      <div className={`toolbar ${css.sheetHead}`}>
        <h3 className="toolbar__title">{title}</h3>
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
            { header: t("importSheet.col.source"), cell: (c) => <Chip tone={c.source === "catalog" ? "neutral" : "info"}>{sourceLabel(c.source)}</Chip>, fit: true },
          ]}
        />
      )}
      {!open && sh.status === "empty" && <p className={`muted ${css.inset}`}>{t("importSheet.empty")}</p>}
      {open && <div className={css.edge}><SheetEditor sheet={sh} held={held} targets={targets} busy={busy} onSave={onSave} /></div>}
    </section>
  );
}

// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useEffectEvent, useMemo, useRef, useState, type Dispatch, type MouseEvent, type SetStateAction } from "react";
import { flushSync } from "react-dom";
import { useQuery } from "@tanstack/react-query";
import { Plus, Trash2, Undo2 } from "lucide-react";
import { t } from "@console/i18n";
import { holdsLetters } from "../../../lib/editable";
import { modHint } from "../../../lib/mod-hint";
import { matches } from "../../../lib/pure/keys";
import { readDelimited } from "../../../lib/pure/sheet-text";
import { announce } from "../../../lib/react/announce";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { PASTED_SHEET, pastedWorkbook } from "../../../lib/sheet-paste";
import { Banner } from "../../../ui/banner/banner";
import { Button, ToggleButton } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { Marker } from "../../../ui/field/field";
import { Kbd } from "../../../ui/kbd/kbd";
import type { Box } from "../../../ui/sheet-grid/place";
import { SheetGrid, type SheetGridColumn } from "../../../ui/sheet-grid/sheet-grid";
import { formQuery, MAX_BYTES, preview } from "../api";
import type { ImportPreview } from "../domain/contract";
import { mappingJson, type Mapping } from "../domain/mapping";
import {
  addRow, change, isBlank, outsideCells, pasteRows, problemsOf, removeRows, rowOfFile, shownText, undo, uploadOf,
  type Edit, type Form, type Problem, type Sheet, type SheetRow,
} from "../domain/sheet-entry";
import { refusalLabel, importError } from "../present";
import { useSheetDraft } from "./use-sheet-draft";
import type { Source } from "./upload-step";
import s from "./sheet-entry.module.css";
import { LocalRefusal } from "../../../lib/refusal";

type Props = {
  /** Kept by the import screen, so going back from the dry run finds every row, registration numbers included. */
  sheet: Sheet | null;
  onSheet: Dispatch<SetStateAction<Sheet | null>>;
  onPreview: (p: ImportPreview, source: Source, mapping: Mapping) => void;
  /** The row of the sent file the dry run was on when it came back to the sheet: the sheet opens on that person. */
  land?: number;
};

const why = (p: Problem) => (p === "required" ? t("importEntry.required") : refusalLabel(p));
const parsePaste = (text: string) => readDelimited(text, { delimiter: "\t" });

/**
 * People typed or pasted into a sheet of the import form's columns, then sent through the same import as a file: the
 * rows become a workbook of the form's header row, every column bound to its field, and the dry run, review and apply
 * that follow are the import's own.
 */
export function SheetEntry(props: Props) {
  const form = useQuery(formQuery);
  return <QueryState q={form} layout="grid">{(f) => <Entry form={f} {...props} />}</QueryState>;
}

function Entry({ form, sheet: kept, onSheet, onPreview, land }: Props & { form: Form }) {
  const { restored, kept: stored } = useSheetDraft(form, kept);
  const sheet = kept ?? restored;
  const update = (next: (current: Sheet) => Sheet) => onSheet((current) => next(current ?? restored));
  const problems = useMemo(() => problemsOf(form), [form]);
  // The rows that had problems when the filter was turned on: a row fixed in place stays in view until it is turned off.
  const [only, setOnly] = useState<ReadonlySet<string> | null>(null);
  const first = (row: string) => ({ row, col: form.columns[0]!.key });
  const [active, setActive] = useState<{ row: string; col: string } | null>(() => {
    const row = land === undefined ? undefined : sheet.rows[rowOfFile(sheet, land)];
    return row ? first(row.id) : null;
  });
  const [notice, setNotice] = useState<string | null>(null);
  const bad = useMemo(() => sheet.rows.filter((r) => Object.keys(problems(r)).length > 0), [sheet.rows, problems]);
  const badCells = useMemo(() => bad.reduce((n, r) => n + Object.keys(problems(r)).length, 0), [bad, problems]);
  const people = useMemo(() => sheet.rows.filter((r) => !isBlank(form, r)).length, [sheet.rows, form]);
  const shown = useMemo(() => (only ? sheet.rows.filter((r) => only.has(r.id)) : sheet.rows), [only, sheet.rows]);

  // The grid writes a gesture (a typed cell, a fill-down, a cleared range) one cell at a time: those writes land as one
  // change, so a 2,000-row fill is one render and one undo step.
  const pending = useRef<Edit[]>([]);
  const onCell = (row: SheetRow, key: string, text: string) => {
    pending.current.push({ id: row.id, key, text });
    if (pending.current.length > 1) return;
    queueMicrotask(() => {
      const edits = pending.current;
      pending.current = [];
      update((current) => change(form, current, edits));
    });
  };
  const onPaste = (block: readonly (readonly string[])[], box: Box | null) => {
    if (!box) return false;
    const { top: r, left: c } = box;
    // Filtered, a paste writes onto the rows in view and adds none.
    update((current) => pasteRows(form, current, only ? current.rows.filter((row) => only.has(row.id)) : current.rows, block, r, c, !only));
    const outside = outsideCells(form, block, c, only ? shown.length - r : Infinity);
    const text = outside ? t("bulkGrid.paste.skipped", { readOnly: 0, outside, kept: 0 }) : null;
    setNotice(text);
    if (text) announce(text);
  };
  const onKeyDown = useEffectEvent((e: KeyboardEvent) => matches(e, "Mod+z") && !holdsLetters(e.target) && (e.preventDefault(), update(undo)));
  // On the whole page: after Remove row the keys are on that button.
  useEffect(() => {
    const listen = (e: KeyboardEvent) => void onKeyDown(e);
    document.addEventListener("keydown", listen);
    return () => document.removeEventListener("keydown", listen);
  }, []);
  const activeRow = shown.find((row) => row.id === active?.row);
  const add = () => {
    const at = activeRow ? sheet.rows.indexOf(activeRow) : sheet.rows.length - 1;
    const next = addRow(sheet, at);
    update(() => next);
    setOnly(null);
    setActive(first(next.rows[at + 1]!.id));
  };
  const addButton = useRef<HTMLButtonElement>(null);
  /** The row below is next, and the focus stays on the button, so pressing it again removes that one. After the last row there is none to remove. */
  const remove = ({ currentTarget }: MouseEvent<HTMLButtonElement>) => {
    if (!activeRow) return;
    const at = shown.indexOf(activeRow), next = shown[at + 1] ?? shown[at - 1];
    flushSync(() => {
      update((current) => removeRows(current, [activeRow.id]));
      setActive(next ? { ...active!, row: next.id } : null);
    });
    (next ? currentTarget : addButton.current)?.focus({ preventScroll: true });
  };

  const columns = useMemo<SheetGridColumn<SheetRow>[]>(() => form.columns.map((col) => ({
    key: col.key,
    header: <>{col.label}{col.required && <Marker required />}</>,
    options: col.kind === "choice" ? col.options?.map((o) => o.label) : col.kind === "unit" ? form.units : col.kind === "company" ? form.companies
      : col.kind === "workplace" ? form.workplaces : undefined,
    blankEdit: col.kind === "identity",
    cell: (row, r) => {
      const v = row.cells[col.key];
      const problem = problems(row)[col.key];
      return {
        // The cell's name carries what it shows (a screen reader reads the name, not the text), the number excepted.
        label: !v ? t("importEntry.cell", { field: col.label, row: r + 1 }) : col.kind === "identity" ? t("importEntry.hidden", { field: col.label, row: r + 1 })
          : t("importEntry.filled", { field: col.label, row: r + 1, value: shownText(col, v) }),
        value: shownText(col, v),
        invalid: problem !== undefined,
        error: problem && t("import.rows.refused", { field: col.label, why: why(problem) }),
      };
    },
  })), [form, problems]);

  const submit = useCommand({
    forget: true,
    run: async () => {
      const upload = uploadOf(form, sheet.rows);
      const file = await pastedWorkbook(upload.text, form.filename, "\t");
      if (file.size > MAX_BYTES) throw new LocalRefusal(t("setup.paste.tooLarge"));
      const mapping: Mapping = { [PASTED_SHEET]: { header_row: 1, columns: upload.columns } };
      return { p: await preview(file, "", "", mappingJson(mapping)), file, mapping, sent: upload.sent };
    },
    onSuccess: ({ p, file, mapping, sent }) => (update((current) => ({ ...current, sent })), onPreview(p, { file, start: "", end: "" }, mapping)),
  });
  const blocked = !people ? t("importEntry.empty") : badCells ? t("importEntry.fix", { count: badCells }) : null;
  const filter = (next: boolean) => (setOnly(next ? new Set(bad.map((r) => r.id)) : null), setActive(null));

  return (
    <Card title={t("importEntry.title")} tools={<>
      <Button ref={addButton} onClick={add}><Plus size={16} aria-hidden />{t("importEntry.add")}</Button>
      <Button disabled={!activeRow} onClick={remove}><Trash2 size={16} aria-hidden />{t("importEntry.remove")}</Button>
      <Button disabled={!sheet.past.length} onClick={() => update(undo)}><Undo2 size={16} aria-hidden />{t("importEntry.undo")}<Kbd keys={modHint("Z")} /></Button>
    </>}>
      <div className="form">
        <div role="group" aria-label={t("importEntry.filter")} className={s.filters}>
          <ToggleButton pressed={only === null} onClick={() => filter(false)}>{t("importEntry.all", { count: people })}</ToggleButton>
          <ToggleButton pressed={only !== null} onClick={() => filter(true)}>{t("importEntry.problems", { count: bad.length })}</ToggleButton>
        </div>
        <p className="muted">{t(stored ? "importEntry.draft" : "draft.unavailable")}</p>
        {notice && <Banner tone="warn" title={notice} />}
        <div className={s.wrap}>
          <SheetGrid rows={shown} rowKey={(row) => row.id} columns={columns} leading={[]}
            tail={{ header: t("importEntry.status"), cell: (row) => {
              const count = Object.keys(problems(row)).length;
              return count ? { tone: "error", content: t("importEntry.bad", { count }) } : { tone: "same", content: isBlank(form, row) ? "" : t("importEntry.ok") };
            } }}
            rowHeader={t("importEntry.row")} label={t("importEntry.title")} activeCell={active} onActiveChange={setActive}
            onCell={onCell} parsePaste={parsePaste} onPaste={onPaste} />
        </div>
        <CommandError error={submit.error} own={importError} />
        <div className="form__actions">
          {blocked ? (
            <DisabledReason control={(p) => <Button {...p} variant="primary">{t("import.preview")}</Button>} reason={blocked} />
          ) : (
            <Button variant="primary" disabled={submit.isPending} onClick={() => submit.mutate(undefined)}>{t("import.preview")}</Button>
          )}
        </div>
      </div>
    </Card>
  );
}

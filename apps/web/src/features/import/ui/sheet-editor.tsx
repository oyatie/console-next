import { t } from "@console/i18n";
import { Button, Check } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { SelectInput } from "../../../ui/field/select-input";
import { Table } from "../../../ui/table";
import type { Classification, ImportSheet } from "../domain/contract";
import { DATED, draftProblem, rereadsSkipped, type Answers, type Draft, type DraftColumn } from "../domain/mapping";
import { allowedTargetsForHeader, restrictedKind } from "../domain/restricted";
import { classLabel, columnFieldId, fieldLabel, sourceLabel } from "../present";
import { IMPORT_CLASSIFICATION, labeled } from "../../../lib/labels";
import { DateInput } from "../../../ui/date/date-input";
import { Field } from "../../../ui/field/field";
import { todayKst } from "../../../lib/pure/today";
import { ColumnLabel } from "./column-label";
import { ReadButton } from "./read-button";
import { SheetProblem } from "./sheet-problem";
import { saveId } from "./use-sheet-answers";

/** The select's value for "not imported" (a column the operator leaves out), sent as null. */
const SKIP_COLUMN = "";
/** How many of a header row's labels its choice shows before "…". */
const PREVIEW_LABELS = 4;
/** Fields whose values are sealed apart and kept out of the stored rows (`employee.json` classes them restricted). */
const SEALED = new Set(["rrn", "phone"]);

/**
 * One sheet's header row and columns, set by the operator: the row that holds the headers (the server offers its
 * likeliest rows), then what each column is, or the whole sheet left out. Nothing is guessed from a near-match label.
 * No answer changes under a reading that was made from the others.
 */
export function SheetEditor({ sheet, draft: d, targets, busy, onAnswer, onSave }: { sheet: ImportSheet; draft: Draft; targets: readonly string[]; busy: boolean; onAnswer: (a: Answers) => void; onSave: () => void }) {
  const rows = [...new Set([...(sheet.header_row != null ? [sheet.header_row] : []), ...(sheet.header_candidates ?? []).map((c) => c.row)])];
  const labelsAt = (row: number) => {
    const cells = row === sheet.header_row ? (sheet.columns ?? []) : (sheet.header_candidates?.find((c) => c.row === row)?.cells ?? []);
    const shown = cells.slice(0, PREVIEW_LABELS).map((c) => c.label).join(", ");
    return cells.length > PREVIEW_LABELS ? `${shown}, …` : shown;
  };
  // Samples are read under the served header row only; another row's columns have none.
  const sampleRows = d.header_row === sheet.header_row ? (sheet.sample_rows ?? []) : [];
  const reread = rereadsSkipped(sheet, d);
  const problem = reread ? null : draftProblem(d);
  const save = t("importSheet.map.save", { name: sheet.name });
  return (
    <div className="form">
      <fieldset className="form__group" disabled={busy}>
        <Check checked={d.skip} onChange={(skip) => onAnswer({ skip })}>{t("importSheet.map.skip", { name: sheet.name })}</Check>
        {!d.skip && (
          <>
            {reread ? (
              <p className="muted">{t("importSheet.map.reread", { name: sheet.name })}</p>
            ) : rows.length > 0 ? (
              <ChoiceField
                label={t("importSheet.map.headerRow", { name: sheet.name })}
                required
                options={rows.map((r) => ({ value: String(r), label: t("importSheet.map.row", { row: r }), description: labelsAt(r) }))}
                value={d.header_row != null ? String(d.header_row) : null}
                onChange={(v) => onAnswer({ header_row: Number(v) })}
              />
            ) : (
              <p className="muted">{t("importSheet.map.noRows")}</p>
            )}
            {d.columns.length > 0 && (
              <Table
                label={t("importSheet.map.columns", { name: sheet.name })}
                mobileLayout="cards"
                rows={d.columns}
                rowId={(c) => c.column}
                columns={[
                  { header: t("importSheet.col.column"), cell: (c) => <span className="code">{c.column}</span>, fit: true },
                  { header: t("importSheet.col.label"), cell: (c) => <ColumnLabel label={c.label} hidden={c.hidden} /> },
                  { header: t("importSheet.col.samples", { count: sampleRows.length, first: sampleRows[0], last: sampleRows.at(-1) }), cell: (c) => <span className="muted">{c.samples?.map((v) => v ?? t("importSheet.sample.empty")).join(" · ")}</span> },
                  { header: t("importSheet.col.target"), card: "action", cell: (c) => <Target c={c} sheet={sheet.name} targets={targets} onChange={(v) => onAnswer({ columns: { [c.column]: v } })} /> },
                  { header: t("importSheet.col.source"), fit: true, cell: (c) => <span className="muted">{c.source && sourceLabel(c.source)}</span> },
                  { header: t("importSheet.col.how"), card: "status", fit: true, cell: (c) => <How c={c} /> },
                ]}
                footerRow={{ cells: [{ key: "tally", span: 6, card: "value", content: t("importSheet.map.tally", {
                  total: d.columns.length, mapped: d.columns.filter((c) => c.target).length, dropped: d.columns.filter((c) => !c.target).length,
                }) }] }}
              />
            )}
          </>
        )}
        {/* Left as it is, the server reads two-digit years against the upload day, which is today. */}
        {!d.skip && d.columns.some((c) => DATED.has(c.target ?? "")) && (
          <Field label={t("importSheet.map.twoDigitYearBase")} required>
            {(p) => <DateInput {...p} label={t("importSheet.map.twoDigitYearBase")} required disabled={busy} today={todayKst()} max={todayKst()}
              value={d.two_digit_year_base ?? todayKst()} onChange={(v) => onAnswer({ two_digit_year_base: v })} />}
          </Field>
        )}
      </fieldset>
      <div className="form__actions">
        {problem ? (
          <DisabledReason control={(p) => <Button {...p} id={saveId(sheet.name)} variant="primary">{save}</Button>} reason={<SheetProblem s={sheet} d={d} problem={problem} />} />
        ) : (
          <ReadButton variant="primary" busy={busy} onClick={onSave}>{save}</ReadButton>
        )}
      </div>
    </div>
  );
}

/** What the import does with the column under its chosen field, as the server classes it; a column left out says how many values it drops (an empty one is plain). */
function How({ c }: { c: DraftColumn }) {
  const kind: Classification = !c.target || SEALED.has(c.target) ? "restricted" : c.target === "worksite_address" ? "location" : "canonical";
  const label = kind === "restricted" && c.target ? t("import.class.restrictedKept")
    : !c.target && restrictedKind(c.label) === "unmapped" ? t("importSheet.restricted.none") : classLabel(kind);
  return <Chip tone={!c.target && c.filled === 0 ? "neutral" : labeled(IMPORT_CLASSIFICATION, kind).tone}>{!c.target && c.filled != null ? t("importSheet.map.dropped", { how: label, count: c.filled }) : label}</Chip>;
}

function Target({ c, sheet, targets, onChange }: { c: DraftColumn; sheet: string; targets: readonly string[]; onChange: (v: string | null) => void }) {
  const allowed = allowedTargetsForHeader(c.label, targets, c.target);
  return (
    <SelectInput
      id={columnFieldId(sheet, c.column)}
      aria-label={t("importSheet.map.target", { sheet, column: c.column, label: c.label })}
      value={c.target ?? SKIP_COLUMN}
      onChange={(e) => onChange(e.target.value === SKIP_COLUMN ? null : e.target.value)}
    >
      <option value={SKIP_COLUMN}>{t("importSheet.map.notImported")}</option>
      {allowed.map((x) => <option key={x} value={x}>{fieldLabel(x)}</option>)}
    </SelectInput>
  );
}

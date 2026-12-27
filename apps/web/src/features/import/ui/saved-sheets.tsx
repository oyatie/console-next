// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Banner } from "../../../ui/banner/banner";
import { Button, Check } from "../../../ui/button/button";
import type { ImportSheet } from "../domain/contract";
import { columnName, leftOut } from "../domain/left-out";
import { draftProblem, savedMappingSheets, type Answers, type Draft, type Mapping } from "../domain/mapping";
import { fieldLabel } from "../present";
import { ReadButton } from "./read-button";
import { SheetProblem } from "./sheet-problem";
import css from "./import.module.css";

/** How many of a sheet's left-out headings stand beside the button before the rest is counted. */
const NAMED = 4;

type Edits = {
  onAnswer: (s: ImportSheet, a: Answers) => void;
  /** Opens a sheet's columns, at one of them. */
  onColumns: (sheet: string, column?: string) => void;
};

/** One click for the sheets whose columns were all saved before, beside what it takes from each and what it leaves out. A sheet that cannot be sent as it stands says why and waits. */
export function SavedSheets({ sheets, mapping, busy, draft, onConfirm, ...edits }: Edits & {
  sheets: readonly ImportSheet[];
  mapping: Mapping;
  busy: boolean;
  draft: (s: ImportSheet) => Draft;
  onConfirm: (sheets: readonly ImportSheet[]) => void;
}) {
  const saved = savedMappingSheets(sheets, mapping);
  if (saved.length === 0) return null;
  const ready = saved.filter((s) => draftProblem(draft(s)) === null);
  // A sheet to be skipped goes with the click, as its line says; it is not one of those confirmed.
  const confirmed = ready.filter((s) => !draft(s).skip).length;
  return (
    <div className={`${css.bar} ${css.inset}`}>
      <fieldset className="form__group" disabled={busy}>
        <ul id="import-sheets-saved" className={css.saved} aria-label={t("importSheet.confirmSaved.list")}>
          {saved.map((s) => <SavedSheet key={s.name} s={s} d={draft(s)} {...edits} />)}
        </ul>
      </fieldset>
      {confirmed > 0 && (
        <ReadButton variant="primary" busy={busy} aria-describedby="import-sheets-saved" onClick={() => onConfirm(ready)}>
          {t("importSheet.confirmSaved", { count: confirmed })}
        </ReadButton>
      )}
    </div>
  );
}

function SavedSheet({ s, d, onAnswer, onColumns }: Edits & { s: ImportSheet; d: Draft }) {
  if (d.skip) return <li>{s.name} · {t("importSheet.status.skipped")}</li>;
  const problem = draftProblem(d);
  const { headings, known } = leftOut(s, d);
  const more = headings.length - NAMED;
  return (
    <li>
      {problem
        ? <Banner tone="warn" title={<>{s.name} · <SheetProblem s={s} d={d} problem={problem} onColumns={onColumns} /></>} />
        : t("importSheet.confirmSaved.item", { name: s.name, count: d.columns.filter((c) => c.target).length })}
      {!problem && headings.length > 0 && <> · {t("importSheet.leftOut", { names: headings.slice(0, NAMED).join(", ") })}</>}
      {!problem && more > 0 && <> <Button variant="link" aria-label={t("importSheet.leftOut.moreOf", { count: more, sheet: s.name })} onClick={() => onColumns(s.name)}>{t("importSheet.leftOut.more", { count: more })}</Button></>}
      {known.map(({ column, field, taken }) => {
        const label = columnName(s, d, column);
        const as = fieldLabel(field);
        return (
          <Check key={column} checked={taken} onChange={(take) => onAnswer(s, { columns: { [column]: take ? field : null } })}>
            {as === label ? t("importSheet.leftOut.take", { label }) : t("importSheet.leftOut.takeAs", { label, field: as })}
          </Check>
        );
      })}
    </li>
  );
}

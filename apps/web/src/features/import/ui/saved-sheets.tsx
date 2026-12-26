// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Button, Check } from "../../../ui/button/button";
import type { ImportSheet } from "../domain/contract";
import { answerColumn, leftOut } from "../domain/left-out";
import { confirmingSaved, draftOf, savedMappingSheets, type Mapping } from "../domain/mapping";
import { fieldLabel } from "../present";
import css from "./import.module.css";

/** How many of a sheet's left-out headings stand beside the button before the rest is counted. */
const NAMED = 4;

/** One click for the sheets whose columns are all as saved, beside what it takes from each and what it leaves out. */
export function SavedSheets({ sheets, mapping, busy, onAnswer, onConfirm, onColumns }: {
  sheets: readonly ImportSheet[];
  mapping: Mapping;
  busy: boolean;
  onAnswer: (m: Mapping) => void;
  onConfirm: (m: Mapping) => void;
  /** Opens a sheet's columns. */
  onColumns: (sheet: string) => void;
}) {
  const saved = savedMappingSheets(sheets, mapping);
  if (saved.length === 0) return null;
  return (
    <div className={`${css.bar} ${css.inset}`}>
      <ul id="import-sheets-saved" className={css.saved} aria-label={t("importSheet.confirmSaved.list")}>
        {saved.map((s) => <SavedSheet key={s.name} s={s} mapping={mapping} busy={busy} onAnswer={onAnswer} onColumns={onColumns} />)}
      </ul>
      <Button variant="primary" disabled={busy} aria-describedby="import-sheets-saved" onClick={() => onConfirm(confirmingSaved(mapping, saved))}>
        {t("importSheet.confirmSaved", { count: saved.length })}
      </Button>
    </div>
  );
}

function SavedSheet({ s, mapping, busy, onAnswer, onColumns }: { s: ImportSheet; mapping: Mapping; busy: boolean; onAnswer: (m: Mapping) => void; onColumns: (sheet: string) => void }) {
  const { headings, known } = leftOut(s, mapping[s.name]);
  const more = headings.length - NAMED;
  return (
    <li>
      {t("importSheet.confirmSaved.item", { name: s.name, count: draftOf(s, mapping[s.name]).columns.filter((c) => c.target).length })}
      {headings.length > 0 && <> · {t("importSheet.leftOut", { names: headings.slice(0, NAMED).join(", ") })}</>}
      {more > 0 && <> <Button variant="link" aria-label={t("importSheet.leftOut.moreOf", { count: more, sheet: s.name })} onClick={() => onColumns(s.name)}>{t("importSheet.leftOut.more", { count: more })}</Button></>}
      {known.map(({ column, heading, field, taken }) => {
        // Its letter tells a column apart from another of its heading.
        const label = known.some((other) => other.column !== column && other.heading === heading) ? `${column} (${heading})` : heading;
        const as = fieldLabel(field);
        return (
          <Check key={column} checked={taken} disabled={busy} onChange={(take) => onAnswer(answerColumn(mapping, s, column, take ? field : null))}>
            {as === label ? t("importSheet.leftOut.take", { label }) : t("importSheet.leftOut.takeAs", { label, field: as })}
          </Check>
        );
      })}
    </li>
  );
}

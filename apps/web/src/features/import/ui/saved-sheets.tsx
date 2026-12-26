// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Button, Check } from "../../../ui/button/button";
import type { ImportSheet } from "../domain/contract";
import { leftOut } from "../domain/left-out";
import { draftProblem, savedMappingSheets, withTarget, type Draft, type Mapping } from "../domain/mapping";
import { fieldLabel } from "../present";
import css from "./import.module.css";

/** How many of a sheet's left-out headings stand beside the button before the rest is counted. */
const NAMED = 4;

type Edits = {
  busy: boolean;
  onDraft: (s: ImportSheet, d: Draft) => void;
  /** Opens a sheet's columns. */
  onColumns: (sheet: string) => void;
};

/** One click for the sheets whose columns were all saved before, beside what it takes from each and what it leaves out. A sheet that cannot be sent as it stands says why and waits. */
export function SavedSheets({ sheets, mapping, draft, onConfirm, ...edits }: Edits & {
  sheets: readonly ImportSheet[];
  mapping: Mapping;
  draft: (s: ImportSheet) => Draft;
  onConfirm: (sheets: readonly ImportSheet[]) => void;
}) {
  const saved = savedMappingSheets(sheets, mapping);
  if (saved.length === 0) return null;
  const ready = saved.filter((s) => draftProblem(draft(s)) === null);
  return (
    <div className={`${css.bar} ${css.inset}`}>
      <ul id="import-sheets-saved" className={css.saved} aria-label={t("importSheet.confirmSaved.list")}>
        {saved.map((s) => <SavedSheet key={s.name} s={s} d={draft(s)} {...edits} />)}
      </ul>
      {ready.length > 0 && (
        <Button variant="primary" disabled={edits.busy} aria-describedby="import-sheets-saved" onClick={() => onConfirm(ready)}>
          {t("importSheet.confirmSaved", { count: ready.length })}
        </Button>
      )}
    </div>
  );
}

function SavedSheet({ s, d, busy, onDraft, onColumns }: Edits & { s: ImportSheet; d: Draft }) {
  if (d.skip) return <li>{s.name} · {t("importSheet.status.skipped")}</li>;
  const problem = draftProblem(d);
  const { headings, known } = leftOut(s, d);
  const more = headings.length - NAMED;
  return (
    <li>
      {problem ? <>{s.name} · {t(`importSheet.map.problem.${problem}`)}</> : t("importSheet.confirmSaved.item", { name: s.name, count: d.columns.filter((c) => c.target).length })}
      {!problem && headings.length > 0 && <> · {t("importSheet.leftOut", { names: headings.slice(0, NAMED).join(", ") })}</>}
      {!problem && more > 0 && <> <Button variant="link" aria-label={t("importSheet.leftOut.moreOf", { count: more, sheet: s.name })} onClick={() => onColumns(s.name)}>{t("importSheet.leftOut.more", { count: more })}</Button></>}
      {known.map(({ column, heading, field, taken }) => {
        // Its letter tells a column apart from another of its heading.
        const label = known.some((other) => other.column !== column && other.heading === heading) ? `${column} (${heading})` : heading;
        const as = fieldLabel(field);
        return (
          <Check key={column} checked={taken} disabled={busy} onChange={(take) => onDraft(s, withTarget(d, column, take ? field : null))}>
            {as === label ? t("importSheet.leftOut.take", { label }) : t("importSheet.leftOut.takeAs", { label, field: as })}
          </Check>
        );
      })}
    </li>
  );
}

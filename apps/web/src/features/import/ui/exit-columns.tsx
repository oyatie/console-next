// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { Field } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import type { ImportSheet } from "../domain/contract";
import { answerExits, exitAnswer, exitQuestions, type AskedColumn, type ExitDay, type ExitQuestion } from "../domain/exit-columns";
import type { Mapping } from "../domain/mapping";
import css from "./import.module.css";

const DAYS = ["last_day", "day_after", "not_exit"] as const;
type Answers = { mapping: Mapping; onAnswer: (m: Mapping) => void };

/** What the file's exit columns hold: one question for each heading, whatever sheets it stands in. */
export function ExitColumns({ sheets, busy, ...answers }: Answers & { sheets: readonly ImportSheet[]; busy: boolean }) {
  const questions = exitQuestions(sheets);
  return questions.map((q) => {
    // Its letter tells a column apart from another of its heading in the sheet, or names one without a heading.
    const lone = !q.label || questions.some((other) => other !== q && other.label === q.label);
    const label = lone ? `${q.columns[0]!.column} (${q.label || t("importSheet.col.noHeader")})` : q.label;
    // No answer changes under a reading that was made from the others.
    return <div key={q.key} className={css.inset}><fieldset className="form__group" disabled={busy}><Question q={q} label={label} {...answers} /></fieldset></div>;
  });
}

function Question({ q, label, mapping, onAnswer }: Answers & { q: ExitQuestion; label: string }) {
  const example = q.columns.find((c) => c.asked.date)?.asked;
  const until = { last_day: example?.date, day_after: example?.day_before, not_exit: null };
  const alone = q.columns.reduce((sum, c) => sum + c.asked.alone, 0);
  const given = new Set(q.columns.map((c) => exitAnswer(mapping, c)));
  const answer = (columns: AskedColumn[]) => (day: string) => onAnswer(answerExits(mapping, columns, day as ExitDay));
  // Every sheet by a person of its own: one sheet may write another day under the heading.
  const column = ({ sheet, column: at, asked: { name, date } }: AskedColumn) =>
    [t("importSheet.exit.column", { sheet, column: at }), ...(name && date ? [name, fmtDate(date)] : [])].join(" · ");
  return (
    <>
      <ChoiceField
        look="cards"
        label={t("importSheet.exit.question", { label, sheets: [...new Set(q.columns.map((c) => c.sheet))].join(", ") })}
        required
        options={DAYS.map((value) => {
          const [day, date] = [t(`importSheet.exit.${value}`), until[value]];
          return { value, label: date ? t("importSheet.exit.example", { day, name: example!.name!, date: fmtDate(date) }) : day };
        })}
        value={given.size === 1 ? [...given][0]! : null}
        onChange={answer(q.columns)}
      />
      {alone > 0 && <div className="muted">{t("importSheet.exit.alone", { count: alone })}</div>}
      {q.columns.length > 1 && (
        <details open>
          <summary>{t(given.size > 1 ? "importSheet.exit.differ" : "importSheet.exit.each")}</summary>
          {q.columns.map((c) => (
            <Field key={`${c.sheet} ${c.column}`} label={column(c)} required>
              {(p) => (
                <SelectInput {...p} value={exitAnswer(mapping, c) ?? ""} onChange={(e) => answer([c])(e.target.value)}>
                  <option value="" disabled>{t("uiChoice.placeholder", { label })}</option>
                  {DAYS.map((day) => <option key={day} value={day}>{t(`importSheet.exit.${day}`)}</option>)}
                </SelectInput>
              )}
            </Field>
          ))}
        </details>
      )}
    </>
  );
}

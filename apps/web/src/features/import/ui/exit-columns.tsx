// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { Field } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import type { ImportSheet } from "../domain/contract";
import { answerColumn, answerQuestion, exitAnswer, exitQuestions, questionAnswer, type AskedColumn, type ExitAnswers, type ExitDay, type ExitQuestion } from "../domain/exit-columns";
import css from "./import.module.css";

const DAYS = ["last_day", "day_after", "not_exit"] as const;

/** What the file's exit columns hold: one question for each heading, whatever sheets it stands in. */
export function ExitColumns({ sheets, answers, onAnswer }: { sheets: readonly ImportSheet[]; answers: ExitAnswers; onAnswer: (a: ExitAnswers) => void }) {
  const questions = exitQuestions(sheets);
  return questions.map((q) => {
    // Its letter tells a column apart from another of its heading in the sheet, or names one without a heading.
    const lone = !q.label || questions.some((other) => other !== q && other.label === q.label);
    const label = lone ? `${q.columns[0]!.column} (${q.label || t("importSheet.col.noHeader")})` : q.label;
    return <div key={q.key} className={css.inset}><Question q={q} label={label} answers={answers} onAnswer={onAnswer} /></div>;
  });
}

function Question({ q, label, answers, onAnswer }: { q: ExitQuestion; label: string; answers: ExitAnswers; onAnswer: (a: ExitAnswers) => void }) {
  const example = q.columns.find((c) => c.asked.date)?.asked;
  const until = { last_day: example?.date, day_after: example?.day_before, not_exit: null };
  const alone = q.columns.reduce((sum, c) => sum + c.asked.alone, 0);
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
        value={questionAnswer(answers, q)}
        onChange={(day) => onAnswer(answerQuestion(answers, q, day as ExitDay))}
      />
      {alone > 0 && <div className="muted">{t("importSheet.exit.alone", { count: alone })}</div>}
      {q.columns.length > 1 && (
        <details open>
          <summary>{t("importSheet.exit.each")}</summary>
          {q.columns.map((c) => (
            <Field key={`${c.sheet} ${c.column}`} label={column(c)} required>
              {(p) => (
                <SelectInput {...p} value={exitAnswer(answers, c) ?? ""} onChange={(e) => onAnswer(answerColumn(answers, c, e.target.value as ExitDay))}>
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

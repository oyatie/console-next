// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState, type ReactNode } from "react";
import { Link, useNavigate } from "@tanstack/react-router";
import { i18n, t } from "@console/i18n";
import { announce } from "../../../lib/react/announce";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { focusOnce } from "../../../lib/react/focus-once";
import { QueryState } from "../../../lib/react/query-state";
import { useOpenedAt } from "../../../lib/react/use-opened";
import { Button, Form } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { commitLabel } from "../../../ui/composer/actions";
import { Field } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { RecordPaneSection } from "../../../ui/patterns/list-record-parts";
import { ListAdd } from "../../../ui/record-actions/record-actions";
import { correctEmployee, isStale, type CorrectionChanges } from "../api";
import { DETAIL_READS } from "../api/data-health";
import { correctCareer } from "../api/list-entry";
import { recordField, renewed } from "../domain/data-health";
import type { FixField } from "../domain/fix";
import { ROW_SPEC, toFields } from "../domain/record-spec";
import { BankAccountField } from "./bank-account-field";
import { ContractForm } from "./contract-form";
import { PlaceForm } from "./data-health-place";
import { FixValue } from "./fix-value";
import { RowEditor } from "./row-editor";
import { RrnEntry } from "./rrn-entry";
import type { Lost } from "./data-health-pane";
import type { Card } from "./use-card";
import { draftText, toChange, type Draft } from "./use-fix-draft";
import s from "./data-health.module.css";

/** The first control to fill; the group itself while its control is still being read, so the keyboard never leaves the pane. */
const focusFirst = (el: HTMLElement | null) => focusOnce(el && (el.querySelector<HTMLElement>("input, select, textarea, button, a") ?? el));

/**
 * The people card's editor for one missing detail. A first record applies at once and asks no reason; saving re-reads
 * the list, which brings the next person up. What only a review can settle has no editor here: the card has it.
 */
export function HealthEditor({ c, field, name, focus, onLost }: { c: Card; field: string; name: string; focus: boolean; onLost: (lost: Lost) => void }) {
  const who = `${c.e.name} ${c.e.employee_number ?? ""}`.trim();
  const value = recordField(field);
  const editor: ReactNode =
    value === "nationality" || value === "residence_status" ? <CodeForm c={c} field={value} name={name} onLost={onLost} />
    : value ? <ValueForm c={c} field={value} name={name} onLost={onLost} />
    : field === "career" ? <CareerForm c={c} name={name} onLost={onLost} />
    : field === "rrn_missing" ? <RrnEntry employeeId={c.e.id} who={who} />
    : field === "bank_account_missing" || field === "bank_account_check" ? <BankAccountField employeeId={c.e.id} who={who} />
    : field === "contract_wage_missing" ? <WageForm c={c} />
    : field === "unplaced" || field === "department_missing" ? <PlaceForm c={c} department={field === "department_missing"} />
    : renewed(field) ? <Link to="/people/$id" params={{ id: c.e.id }} search={{ act: "CONTRACT_RENEWAL" }} className={buttonClass("secondary", { size: "sm" })}>{t("dataHealth.pane.renew")}</Link>
    : null;
  if (!editor) return null;
  const title = renewed(field) ? name : t("dataHealth.pane.first", { field: name });
  return <RecordPaneSection title={title}><div ref={focus ? focusFirst : undefined} role="group" aria-label={title} tabIndex={-1}>{editor}</div></RecordPaneSection>;
}

type Save = { name: string; onLost: (lost: Lost) => void };

/** Once a colleague has recorded the detail, the person leaves the list and the pane with it: `onLost` says so outside the pane. */
function useSave(c: Card, { name, onLost }: Save) {
  const opened = useOpenedAt(c.at, c.at);
  return useCommand({
    run: ({ changes, mine }: { changes: CorrectionChanges; mine: string }) => correctEmployee(c.e.id, opened.at, changes).catch((e) => {
      opened.refused(e);
      if (isStale(e)) onLost({ error: e, said: [t("empCard.quick.left", { field: name }), mine && `${t("empFix.conflict.mine")} ${mine}`].filter(Boolean).join(" · ") });
      throw e;
    }),
    invalidates: DETAIL_READS,
    settle: true,
    announce: () => t("dataHealth.pane.saved", { field: name, name: c.e.name }),
  });
}

function SaveForm({ name, save, changes, mine, children }: { name: string; save: ReturnType<typeof useSave>; changes: CorrectionChanges | null; mine: string; children: ReactNode }) {
  return (
    <Form className={s.form} aria-label={name} noValidate onSubmit={() => changes ? save.mutate({ changes, mine }) : announce(t("empFix.cons.press"))}>
      {children}
      <CommandError error={save.error} />
      <div className={s.save}><Button type="submit" variant="primary" size="sm" aria-disabled={changes ? undefined : true} disabled={save.isPending}>{commitLabel({ kind: "profile", mode: "save" })}</Button></div>
    </Form>
  );
}

function ValueForm({ c, field, name, onLost }: Save & { c: Card; field: FixField }) {
  const [value, setValue] = useState<Draft>(null);
  const save = useSave(c, { name, onLost });
  return <SaveForm name={name} save={save} changes={toChange(field, value, c)} mine={draftText(field, value, c)}><FixValue c={c} field={field} value={value} onChange={setValue} /></SaveForm>;
}

function CodeForm({ c, field, name, onLost }: Save & { c: Card; field: "nationality" | "residence_status" }) {
  const [code, setCode] = useState("");
  const save = useSave(c, { name, onLost });
  const nationality = field === "nationality";
  return (
    <QueryState q={c.personal}>
      {(facts) => {
        const options = ((nationality ? facts.countries : facts.residence_statuses) ?? [])
          .map((o) => ({ code: o.code, text: `${i18n.locale === "ko" ? o.label_ko : o.label_en} · ${o.code}` }))
          .sort((a, b) => (nationality ? a.text.localeCompare(b.text, i18n.locale) : 0));
        return <SaveForm name={name} save={save} changes={code ? { [field]: code } : null} mine={code}>
          <Field label={name} required>
            {(p) => (
              <SelectInput {...p} value={code} onChange={(event) => setCode(event.target.value)}>
                <option value="">{t("register.run.typePick")}</option>
                {options.map((o) => <option key={o.code} value={o.code}>{o.text}</option>)}
              </SelectInput>
            )}
          </Field>
        </SaveForm>;
      }}
    </QueryState>
  );
}

/** Someone with no earlier job is recorded as such, which is what the register asks for. */
function CareerForm({ c, name, onLost }: Save & { c: Card }) {
  const [adding, setAdding] = useState(false);
  const save = useSave(c, { name, onLost });
  const recordNone = () => save.mutate({ changes: { careers: [] as never }, mine: "" });
  if (adding)
    return (
      <RowEditor
        section="career"
        spec={ROW_SPEC.career!}
        reads="/api/v1/employees/{id}/register-facts"
        onClose={() => setAdding(false)}
        onSave={(row) => correctCareer(c.e.id, c.register.data, { now: toFields(ROW_SPEC.career!, row) as never })}
      />
    );
  return (
    <div className={s.save}>
      <CommandError error={save.error} />
      <ListAdd object={t("empRec.career")} onAdd={() => setAdding(true)} />
      <Button size="sm" disabled={save.isPending} onClick={recordNone}>{t("dataHealth.pane.noCareer")}</Button>
    </div>
  );
}

/** The contract that states the wage. Someone with a contract on record for those days corrects that one, on the card. */
function WageForm({ c }: { c: Card }) {
  const [open, setOpen] = useState(true);
  const navigate = useNavigate();
  return open
    ? <ContractForm employeeId={c.e.id} name={c.e.name} onClose={() => setOpen(false)} onCorrect={() => void navigate({ to: "/people/$id", params: { id: c.e.id }, search: {} })} />
    : <Button size="sm" onClick={() => setOpen(true)}>{t("facts.contracts.record")}</Button>;
}

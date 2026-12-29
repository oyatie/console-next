// SPDX-License-Identifier: LicenseRef-Proprietary
import { useId, useState } from "react";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Composer } from "../../../ui/composer/composer";
import { Field, TextInput } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { DateInput } from "../../../ui/date/date-input";
import { MoneyField, NumberField } from "../../../ui/number-field/number-field";
import { validationProblem } from "../../../ui/number-field/number-format";
import { useFarAbove } from "../../../ui/number-field/use-far-above";
import { recordContractWage, payGroupSchemas, type ContractWage } from "../api";
const rules = payGroupSchemas.ContractWage.properties;
const refusal = (code: string) => ({
  employee_exited_read_only: t("payroll.refuse.employee_exited_read_only"),
  contract_wage_exists: t("payroll.refuse.contract_wage_exists"),
}[code]);
/** A new contract wage beside the draft it changes. The basis and the hours start from the wage in force: a raise rarely changes them. */
export function ContractWageForm({ employeeId, current, onClose }: { employeeId: string; current?: Pick<ContractWage, "wage_kind" | "monthly_standard_hours" | "amount_won"> | null; onClose: () => void }) {
  const formId = useId();
  const [effective, setEffective] = useState("");
  const [kind, setKind] = useState<ContractWage["wage_kind"] | "">(current?.wage_kind ?? "");
  const [amount, setAmount] = useState("");
  const [hours, setHours] = useState(current?.monthly_standard_hours ? String(current.monthly_standard_hours) : "");
  const [source, setSource] = useState("");
  // The basis and the hours stay for the next wage, so what is unsaved is measured from the last save.
  const [saved, setSaved] = useState({ kind, hours });
  const dirty = Boolean(effective || amount || source) || kind !== saved.kind || hours !== saved.hours;
  const save = useCommand({ run: recordContractWage, invalidates: ["/api/v1/payroll/employees"], settle: true, announce: () => t("payroll.employee.saved"), onSuccess: (_, { body }) => {
    setEffective(""); setAmount(""); setSource(""); setSaved({ kind: body.wage_kind, hours: String(body.monthly_standard_hours) });
  } });
  // Said under the field as it is typed, not only in the browser's passing bubble on save.
  const amountProblem = validationProblem(amount, { variant: "money", min: rules.amount_won.minimum, max: Number.MAX_SAFE_INTEGER });
  const farAbove = useFarAbove(amount, kind === current?.wage_kind ? current?.amount_won : null);
  return <Composer formId={formId} title={t("payroll.employee.record")} action={{ kind: "contractWage", mode: "save" }} onClose={onClose} dirty={dirty} pending={save.isPending} consequence={t("payroll.employee.appendOnly")}
    notice={<><CommandError error={save.error} own={refusal} />{save.isSuccess && <p role="status">{t("payroll.employee.saved")}</p>}</>}
    onSubmit={() => {
    if (!(document.getElementById(formId) as HTMLFormElement).reportValidity() || !kind || !effective || !source.trim() || !Number.isSafeInteger(Number(amount)) || !Number.isSafeInteger(Number(hours))) return false;
    save.mutate({ employeeId, body: { effective_from: effective, wage_kind: kind, amount_won: Number(amount), monthly_standard_hours: Number(hours), source_note: source.trim() } });
  }}>
    <Field label={t("payroll.employee.effective")} required>{control => <DateInput {...control} value={effective} onChange={setEffective} />}</Field>
    <Field label={t("payroll.employee.kind")} required>{control => <SelectInput {...control} value={kind} onChange={event => setKind(event.target.value as ContractWage["wage_kind"])}><option value="" disabled>{t("payroll.setup.choose")}</option>{rules.wage_kind.enum.map(value => <option key={value} value={value}>{t(`payroll.rule.${value}`)}</option>)}</SelectInput>}</Field>
    <Field label={t("payroll.employee.amount")} required error={amountProblem ? t(`uiField.${amountProblem}`) : undefined} warning={farAbove}>{control => <MoneyField {...control} min={rules.amount_won.minimum} max={Number.MAX_SAFE_INTEGER} value={amount} onChange={setAmount} />}</Field>
    <Field label={t("payroll.employee.hours")} required>{control => <NumberField {...control} variant="integer" min={rules.monthly_standard_hours.minimum} max={rules.monthly_standard_hours.maximum} step={1} value={hours} onChange={setHours} />}</Field>
    <Field label={t("payroll.employee.source")} required>{control => <TextInput {...control} maxLength={rules.source_note.maxLength} pattern={".*\\S.*"} value={source} onChange={event => setSource(event.target.value)} />}</Field>
  </Composer>;
}

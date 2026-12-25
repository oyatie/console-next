import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { DateField } from "../../../ui/date/date-field";
import { datePresets } from "../../../ui/date/date-text";
import { Field, TextInput } from "../../../ui/field/field";
import { MaskedField } from "../../../ui/masked-field/masked-field";
import { wholeProblem } from "../../../ui/number-field/whole-amount";
import { WholeInput } from "../../../ui/number-field/whole-input";
import { FORMATS } from "../../../lib/pure/formats";
import { label } from "../../../lib/labels";
import { EMPLOYMENT_TYPES, type Draft, type EmploymentType, type Gap } from "../domain/register";
import s from "./register.module.css";

type Set = <K extends keyof Draft>(k: K, v: Draft[K]) => void;
const TYPE = { type: "employmentType", values: EMPLOYMENT_TYPES };

type FieldProps = { d: Draft; set: Set; shown: ReadonlySet<Gap> };

/** `quick`: the date chips (today, next Monday) and what the date makes the person. */
export const HireField = ({ d, set, shown, today, tried, hireRefusal, quick, onUnsaved }: FieldProps & { today: string; tried: boolean; onUnsaved?: (unsaved: boolean) => void; hireRefusal?: string | null; quick?: boolean }) => (
  <DateField
    label={t("register.hire")}
    required
    today={today}
    presets={quick ? datePresets(today, ["today", "nextMonday"]) : undefined}
    value={d.hire}
    onChange={(v) => set("hire", v)}
    onUnsaved={onUnsaved}
    echo={hireRefusal || !quick ? undefined : t(d.hire > today ? "register.hire.future" : "register.hire.past")}
    error={hireRefusal || (shown.has("hire") ? t("register.err.hire") : undefined)}
    remedy={hireRefusal ? <Link to="/people/import">{t("import.title")}</Link> : undefined}
    showErrors={tried}
  />
);

export const TypeField = ({ d, set, shown, look }: FieldProps & { look?: "chips" }) => (
  <ChoiceField
    label={t("register.type")} required={false}
    look={look}
    options={EMPLOYMENT_TYPES.map((v) => ({ value: v, label: label(TYPE, v) }))}
    value={d.type}
    onChange={(v) => set("type", v as EmploymentType)}
    error={shown.has("type") ? t("register.err.type") : undefined}
  />
);

/** Optional, so only text that is no day after the start is wrong, which the field says itself. */
export const ContractEndField = ({ d, set, today }: Omit<FieldProps, "shown"> & { today: string }) => (
  <DateField label={t("register.contractEnd")} required={false} today={today} min={d.hire || undefined} value={d.contractEnd} onDraftChange={(v) => set("contractEnd", v)} onChange={(v) => set("contractEnd", v)} />
);

export const PhoneField = ({ d, set, shown }: FieldProps) => (
  <MaskedField label={t("register.phone")} required={false} format={FORMATS.phone} value={d.phone} onChange={(v) => set("phone", v)} error={shown.has("phone") ? t("register.err.phone") : undefined} />
);

export const PositionField = ({ d, set, shown }: FieldProps) => (
  <Field label={t("register.position")} required={false} error={shown.has("position") ? t("register.err.position") : undefined}>
    {(p) => <TextInput {...p} value={d.position} onChange={(e) => set("position", e.target.value)} />}
  </Field>
);

export const PayField = ({ d, set, shown, hint, hintHeld, warning }: FieldProps & { hint?: string; hintHeld?: boolean; warning?: string }) => (
  <Field label={t("register.pay")} required={false} hint={hint} hintHeld={hintHeld} warning={warning} error={shown.has("pay") ? wholeProblem(d.pay) ?? t("register.err.pay") : undefined}>
    {(p) => <WholeInput {...p} value={d.pay} onValue={(pay) => set("pay", pay)} />}
  </Field>
);

/**
 * When and how: start date chips (no default, weekday echo, what the date makes the person), the nine employment type chips (no
 * default), and the fields the server still needs today (phone, title, base pay).
 */
export function RegisterTerms({ d, set, shown, today, tried, hireRefusal, consoleMode }: { d: Draft; set: Set; shown: ReadonlySet<Gap>; today: string; tried: boolean; hireRefusal?: string | null; consoleMode?: boolean }) {
  return (
    <>
      <div className={s.termsRow}>
        <HireField quick d={d} set={set} shown={shown} today={today} tried={tried} hireRefusal={hireRefusal} />
        <TypeField d={d} set={set} shown={shown} look={consoleMode ? undefined : "chips"} />
      </div>
      {d.type === "CONTRACT" && <ContractEndField d={d} set={set} today={today} />}
      <fieldset className={s.extra}>
        <legend className={s.flabel}>{t("register.extra.title")}</legend>
        <div className={s.extraRow}>
          <PhoneField d={d} set={set} shown={shown} />
          <PositionField d={d} set={set} shown={shown} />
          <PayField d={d} set={set} shown={shown} />
        </div>
      </fieldset>
    </>
  );
}

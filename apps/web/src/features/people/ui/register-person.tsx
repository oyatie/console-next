import { useId, useRef, type ReactNode } from "react";
import { t } from "@console/i18n";
import { ID_TYPE, label } from "../../../lib/labels";
import { FORMATS } from "../../../lib/pure/formats";
import { focusSoon } from "../../../lib/react/announce";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { Field, TextInput } from "../../../ui/field/field";
import { DateInput } from "../../../ui/date/date-input";
import { fmtLongDay, typedProblem } from "../../../ui/date/date-text";
import { parseTyped } from "../../../ui/date/days";
import { MaskedField } from "../../../ui/masked-field/masked-field";
import { numberKind, type Draft, type Gap } from "../domain/register";
import { useNamePaste } from "./use-name-paste";
import s from "./register.module.css";

type Set = <K extends keyof Draft>(k: K, v: Draft[K]) => void;
type FieldProps = { d: Draft; set: Set; shown: ReadonlySet<Gap> };

export function NameField({ d, set, shown }: FieldProps) {
  const { field, pasted } = useNamePaste();
  return (
    <Field label={t("register.name")} required warning={pasted} error={shown.has("name") ? t("register.err.name") : undefined}>
      {(p) => <TextInput {...p} {...field} name="name" placeholder={t("register.name.placeholder")} value={d.name} onChange={(e) => set("name", e.target.value)} />}
    </Field>
  );
}

/** The registration number, its label naming the kind its 7th digit says. */
export function NumberField({ shown, value, onChange, hint, conceal }: { shown: ReadonlySet<Gap>; value: string; onChange: (digits: string) => void; hint?: ReactNode; conceal?: { from: number; mark: string } }) {
  const kind = numberKind(value);
  return <MaskedField label={kind ? label(ID_TYPE, kind) : t("register.rrn")} required={false} format={FORMATS.rrn} value={value} onChange={onChange} hint={hint} conceal={conceal} error={shown.has("rrn") ? t("register.err.rrn") : undefined} />;
}

/** `bare`: the field alone, where its row says no more than its name. */
export function BirthField({ d, set, shown, bare }: FieldProps & { bare?: boolean }) {
  const birth = parseTyped(d.birth);
  return (
    <Field
      label={t("register.birth")}
      required={bare ? false : null}
      tag={bare ? undefined : <span className={s.tag}>{t("register.birth.tag")}</span>}
      hint={"date" in birth ? <span className={s.ok}>{fmtLongDay(birth.date, false)}</span> : bare || shown.has("birth") ? undefined : t("register.birth.hint")}
      error={shown.has("birth") ? (typedProblem(birth) ?? undefined) : undefined}
    >
      {(p) => <DateInput {...p} className="num" value={d.birth} onDraftChange={(v) => set("birth", v)} onChange={(v) => set("birth", v)} />}
    </Field>
  );
}

/** Assigned by rule or typed; `next`: what the rule gives this person, where a rule says. Pressing "typed" leads to its input. */
export function EmployeeNumberField({ d, set, shown, look, next }: FieldProps & { look?: "chips"; next?: string | null }) {
  const id = useId();
  // Only a press moves on to the input: an arrow key also chooses what it passes over, and must stay there (WCAG 3.2.2).
  const pressed = useRef(false);
  const error = shown.has("number") ? t("register.err.number") : undefined;
  return (
    <div className={s.numberCol} onPointerDownCapture={() => { pressed.current = true; }} onKeyDownCapture={() => { pressed.current = false; }}>
      <ChoiceField
        label={t("register.number")}
        required={false}
        look={look}
        options={[{ value: "auto", label: t("register.number.auto") }, { value: "manual", label: t("register.number.manual") }]}
        value={d.numberMode}
        onChange={(v) => {
          set("numberMode", v as Draft["numberMode"]);
          if (v === "manual" && pressed.current) focusSoon(id);
        }}
        hint={next && d.numberMode === "auto" ? t("register.number.next", { number: next }) : undefined}
      />
      {d.numberMode === "manual" && (
        <div className={s.numberTyped}>
          <TextInput id={id} className="num" aria-label={t("register.number.manualLabel")} aria-invalid={error ? true : undefined} aria-describedby={error && `${id}-error`} value={d.number} onChange={(e) => set("number", e.target.value)} />
          {error && <div id={`${id}-error`} className={s.err}>{error}</div>}
        </div>
      )}
    </div>
  );
}

/**
 * Who: name, registration number, birth date and employee number. The number's digits are held by the sheet, outside the
 * draft, and its label follows the kind its 7th digit names; without `onIdNumber` (someone who cannot record a number) the
 * field is left out. Errors show only after a commit attempt (`shown`).
 */
export function RegisterPerson({ d, set, shown, consoleMode, idNumber = "", onIdNumber }: {
  d: Draft; set: Set; shown: ReadonlySet<Gap>; consoleMode?: boolean; idNumber?: string; onIdNumber?: (digits: string) => void;
}) {
  return (
    <div className={s.personRow}>
      <NameField d={d} set={set} shown={shown} />
      {onIdNumber && <NumberField shown={shown} value={idNumber} onChange={onIdNumber} />}
      <BirthField d={d} set={set} shown={shown} />
      <EmployeeNumberField d={d} set={set} shown={shown} look={consoleMode ? undefined : "chips"} />
    </div>
  );
}

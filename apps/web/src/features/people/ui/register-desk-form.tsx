// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ChevronDown, ChevronRight } from "lucide-react";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { rulesQuery } from "../../../reference/identifiers/api";
import { Button } from "../../../ui/button/button";
import { Field, TextInput } from "../../../ui/field/field";
import { FieldRow } from "../../../ui/field-row/field-row";
import { wholeOf } from "../../../ui/number-field/whole-amount";
import { minimumWageQuery } from "../api";
import { RRN_CONCEAL } from "../domain/card";
import { numberBirth, numberSex, type Draft, type Gap } from "../domain/register";
import { nextNumber } from "../domain/register-place";
import { BirthField, EmployeeNumberField, NameField, NumberField } from "./register-person";
import { RegisterPlace } from "./register-place";
import { ContractEndField, HireField, PayField, PhoneField, PositionField, TypeField } from "./register-terms";
import type { RegisterForm } from "./use-register-form";
import s from "./register-desk.module.css";

const EXTRA: readonly Gap[] = ["birth", "position", "phone", "workEmail"];

/**
 * What the monthly minimum wage says beside the pay: the amount from the start date, the next year's once it is known, and
 * whether the pay is under either. A monthly floor holds for a full week of an employee's own work, so for the types
 * without one nothing is said.
 */
function usePayFloor({ d, today, tenantWide }: Pick<RegisterForm, "today" | "tenantWide"> & { d: Draft }) {
  const on = d.hire || today;
  const from = `${Number(on.slice(0, 4)) + 1}-01-01`;
  const enabled = tenantWide && (d.type === null || d.type === "REGULAR" || d.type === "CONTRACT" || d.type === "INTERN");
  const now = useQuery({ ...minimumWageQuery(on), enabled }).data?.floor_won;
  const later = useQuery({ ...minimumWageQuery(from), enabled }).data?.floor_won;
  if (!enabled) return {};
  // The line is kept from the start, so the figure landing moves nothing under it.
  if (now == null) return { hint: "\u00a0", hintHeld: true };
  const next = later != null && later !== now ? later : null;
  const pay = wholeOf(d.pay);
  return {
    hint: next ? t("register.pay.floorNext", { won: now, date: fmtDate(from), next }) : t("register.pay.floor", { won: now }),
    warning: pay === null ? undefined : pay < now ? t("register.pay.below") : next && pay < next ? t("register.pay.belowFrom", { date: fmtDate(from) }) : undefined,
  };
}

/** One person as the page's rows: the label at the left, the control at the right, in the order a hire is told. */
export function RegisterDeskForm({ form: f }: { form: RegisterForm }) {
  const { d, set, shown } = f;
  const field = { d, set, shown };
  const [opened, setOpened] = useState(false);
  const more = opened || EXTRA.some((g) => shown.has(g));
  const rules = useQuery({ ...rulesQuery, retry: false }).data;
  const floor = usePayFloor(f);
  const birth = numberBirth(f.numberShown), sex = numberSex(f.numberShown);
  const extra = [...(f.setNumber ? [t("register.birth")] : []), t("register.position"), t("register.phone"), t("facts.workEmail")].join(" · ");
  return (
    <>
      <FieldRow><NameField {...field} /></FieldRow>
      {/* The number says the birth date; whoever may not record one gives the date itself. */}
      <FieldRow>
        {f.setNumber
          // A number shown for one person is hidden again for the next.
          ? <NumberField key={f.turn} shown={shown} value={f.numberShown} onChange={f.setNumber} conceal={RRN_CONCEAL} hint={birth && sex ? `${birth} · ${t(`empCard.sex.${sex}`)}` : undefined} />
          : <BirthField bare {...field} />}
      </FieldRow>
      <FieldRow className={s.place} held={!f.place && !shown.has("unit")}>
        <RegisterPlace consoleMode unplaced={f.tenantWide} d={d} set={set} units={f.units} options={f.options} workplaces={f.workplaces} shown={shown} hireLabel={d.hire ? fmtDate(d.hire) : null} hidePreview={Boolean(f.hireRefusal)} />
      </FieldRow>
      <FieldRow><HireField {...field} onUnsaved={f.setHireBegun} today={f.today} tried={f.tried} hireRefusal={f.hireRefusal} /></FieldRow>
      <FieldRow beside className={s.number}><EmployeeNumberField {...field} next={rules && nextNumber(rules, f.place)} /></FieldRow>
      <FieldRow><TypeField {...field} /></FieldRow>
      {d.type === "CONTRACT" && <FieldRow><ContractEndField d={d} set={set} today={f.today} /></FieldRow>}
      <FieldRow><PayField {...field} {...floor} /></FieldRow>
      <div role="group" aria-label={t("register.extra.title")}>
        <FieldRow label={t("register.extra.title")}>
          <Button size="sm" aria-expanded={more} onClick={() => setOpened(!more)}>{more ? <ChevronDown size={14} aria-hidden /> : <ChevronRight size={14} aria-hidden />}{extra}</Button>
        </FieldRow>
        {more && <>
          {f.setNumber && <FieldRow><BirthField bare {...field} /></FieldRow>}
          <FieldRow><PositionField {...field} /></FieldRow>
          <FieldRow><PhoneField {...field} /></FieldRow>
          <FieldRow>
            <Field label={t("facts.workEmail")} required={false} error={shown.has("workEmail") ? t("facts.workEmail.invalid") : undefined}>
              {(p) => <TextInput {...p} type="email" autoComplete="off" value={d.workEmail} onChange={(e) => set("workEmail", e.target.value)} />}
            </Field>
          </FieldRow>
        </>}
      </div>
    </>
  );
}

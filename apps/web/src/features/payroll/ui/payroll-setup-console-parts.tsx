// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Field, FieldSet } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { KeyValue } from "../../../ui/key-value/key-value";
import { RecordSection } from "../../../ui/record/record-section";
import type { PayGroupDraft } from "../domain/pay-group-input";
import { payDateRule, periodRule } from "../present";
import { lastDay, payDate, payDay } from "./use-pay-group-schema";
import s from "./payroll-console.module.css";

type SetupOption<T> = { value: T; label: string };

export function Choice<T extends string | number | boolean>({
  label,
  value,
  options,
  onChange,
  missing,
}: {
  label: string;
  value: T | undefined;
  options: readonly SetupOption<T>[];
  onChange: (value: T) => void;
  /** The form was sent without it. */
  missing?: boolean;
}) {
  return (
    <Field label={label} required error={missing && value === undefined ? t("payroll.setup.choose") : undefined}>
      {control => (
        <SelectInput
          {...control}
          value={value === undefined ? "" : String(value)}
          onChange={event => {
            const option = options.find(row => String(row.value) === event.target.value);
            if (option) onChange(option.value);
          }}
        >
          <option value="" disabled>
            {t("payroll.setup.choose")}
          </option>
          {options.map(row => (
            <option key={String(row.value)} value={String(row.value)}>
              {row.label}
            </option>
          ))}
        </SelectInput>
      )}
    </Field>
  );
}

export function PayGroupSetupAside({
  entities,
  draft,
}: {
  entities: readonly { id: string; name?: string | null }[];
  draft: PayGroupDraft;
}) {
  const { pay_date_rule: pay, base_period: base, variable_period: variable } = draft;
  const period = ({ month_offset, start_day }: PayGroupDraft["base_period"]) =>
    month_offset === undefined || start_day === undefined ? t("payroll.setup.choose") : periodRule({ month_offset, start_day });
  return (
    <div className={s.asideStack}>
      <RecordSection id="setup-preview" title={t("payroll.setup.previewTitle")}>
        <bdi className="muted">{t("payroll.setup.explicit")}</bdi>
        <KeyValue
          readOnly
          items={[
            {
              key: "entity",
              label: t("payroll.entity"),
              value: entities.find(e => e.id === draft.legal_entity_id)?.name ?? t("payroll.setup.choose"),
            },
            {
              key: "payDate",
              label: t("payroll.payDateRule"),
              value: pay.month_offset === undefined || pay.day === undefined || !pay.non_business_day ? t("payroll.setup.choose")
                : payDateRule({ month_offset: pay.month_offset, day: pay.day, non_business_day: pay.non_business_day }),
            },
            {
              key: "base",
              label: t("payroll.basePeriod"),
              value: period(base),
            },
            {
              key: "variable",
              label: t("payroll.variablePeriod"),
              value: period(variable),
            },
          ]}
        />
      </RecordSection>
    </div>
  );
}

export function OptionalCutoffFieldSet({
  cutoff,
  onChange,
}: {
  cutoff: PayGroupDraft["attendance_cutoff_rule"];
  onChange: (next: PayGroupDraft["attendance_cutoff_rule"]) => void;
}) {
  const dayOptions = [
    ...Array.from({ length: payDay.maximum - payDay.minimum + 1 }, (_, n) => ({
      value: n + payDay.minimum,
      label: t("payroll.rule.day", { day: n + payDay.minimum }),
    })),
    ...lastDay.enum.map(value => ({ value, label: t("payroll.rule.lastDay") })),
  ];
  return (
    <FieldSet label={t("payroll.attendanceCutoffRule")} required={false}>
      <div className={s.fieldGrid}>
        <Field label={t("payroll.setup.month")} required={false}>
          {control => (
            <SelectInput
              {...control}
              value={cutoff?.month_offset === undefined ? "" : String(cutoff.month_offset)}
              onChange={e => {
                const raw = e.target.value;
                onChange({ ...cutoff, month_offset: raw === "" ? undefined : (Number(raw) as 0 | 1) });
              }}
            >
              <option value="">{t("payroll.setup.choose")}</option>
              {payDate.month_offset.enum.map(value => (
                <option key={String(value)} value={String(value)}>
                  {t(`payroll.rule.payMonth.${value}`)}
                </option>
              ))}
            </SelectInput>
          )}
        </Field>
        <Field label={t("payroll.setup.cutoffDay")} required={false}>
          {control => (
            <SelectInput
              {...control}
              value={cutoff?.day === undefined ? "" : String(cutoff.day)}
              onChange={e => {
                const raw = e.target.value;
                const hit = dayOptions.find(o => String(o.value) === raw);
                onChange({ ...cutoff, day: hit ? hit.value : undefined });
              }}
            >
              <option value="">{t("payroll.setup.choose")}</option>
              {dayOptions.map(row => (
                <option key={String(row.value)} value={String(row.value)}>
                  {row.label}
                </option>
              ))}
            </SelectInput>
          )}
        </Field>
      </div>
    </FieldSet>
  );
}

// SPDX-License-Identifier: LicenseRef-Proprietary
import { useRef } from "react";
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { DateRangePicker, type DateRange } from "../../../ui/date-range/date-range-picker";
import { Field, TextInput } from "../../../ui/field/field";
import { SelectField, type SelectOption } from "../../../ui/select/select-field";
import { ServerPicker, type PickerOption } from "../../../ui/server-picker/server-picker";
import type { HeadRole } from "../api";
import s from "./head-appointments-panel.module.css";

type HeadAppointmentFormProps = {
  /** Scopes the server's field refusals (`data-field`) to this form. */
  id: string;
  role: HeadRole;
  onRoleChange: (next: HeadRole) => void;
  roleOptions: SelectOption[];
  query: string;
  onQueryChange: (q: string) => void;
  personOptions: PickerOption[];
  employeeId: string | null;
  onEmployeeChange: (id: string | null) => void;
  peopleLoading: boolean;
  range: DateRange;
  onRangeChange: (next: DateRange) => void;
  onRangeInvalid: (invalid: boolean) => void;
  today: string;
  actingMissingEnd: boolean;
  submittedAttempt: boolean;
  actingTargetOptions: SelectOption[];
  actingForId: string | null;
  onActingForChange: (id: string | null) => void;
  memo: string;
  onMemoChange: (memo: string) => void;
  canSubmit: boolean;
  pending: boolean;
  onSubmit: () => void;
  onCancel: () => void;
};

export function HeadAppointmentForm({
  id,
  role,
  onRoleChange,
  roleOptions,
  query,
  onQueryChange,
  personOptions,
  employeeId,
  onEmployeeChange,
  peopleLoading,
  range,
  onRangeChange,
  onRangeInvalid,
  today,
  actingMissingEnd,
  submittedAttempt,
  actingTargetOptions,
  actingForId,
  onActingForChange,
  memo,
  onMemoChange,
  canSubmit,
  pending,
  onSubmit,
  onCancel,
}: HeadAppointmentFormProps) {
  const box = useRef<HTMLDivElement>(null);
  const startMissing = range.start.trim() === "";
  const rangeError = !submittedAttempt ? undefined : startMissing ? t("org.heads.startRequired") : actingMissingEnd ? t("org.heads.actingRequiresEnd") : undefined;
  // The period marks both dates invalid for its error; when the acting head's end date is the only gap, the end date takes focus.
  const endOnly = Boolean(employeeId) && !startMissing && actingMissingEnd;
  const focusGap = () => requestAnimationFrame(() => {
    const invalid = box.current?.querySelectorAll<HTMLElement>('[data-invalid] input, :is(input, select, textarea)[aria-invalid="true"]');
    (endOnly ? invalid?.[invalid.length - 1] : invalid?.[0])?.focus();
  });
  return (
    <div ref={box} id={id} className={s.form}>
      <SelectField
        label={t("org.heads.role")}
        placeholder={t("org.heads.rolePlaceholder")}
        options={roleOptions}
        value={role}
        onChange={(next) => onRoleChange(next as HeadRole)}
      />

      <div data-field="employee_id">
        <ServerPicker
          label={t("org.heads.person")}
          query={query}
          onQueryChange={onQueryChange}
          options={personOptions}
          value={employeeId}
          onChange={onEmployeeChange}
          group={t(query.trim() ? "orgUnit.head.found" : "orgUnit.head.members")}
          loading={peopleLoading}
          empty={t("orgUnit.head.none")}
          error={submittedAttempt && !employeeId ? t("org.heads.personRequired") : undefined}
        />
      </div>

      {/* The server's end-date refusal lands on this period's first control: the picker does not expose the end input alone. */}
      <div data-field="valid_to">
        <DateRangePicker
          label={t("org.heads.period")}
          startLabel={t("org.heads.validFrom")}
          endLabel={t("org.heads.validTo")}
          required={role === "ACTING"}
          value={range}
          onChange={onRangeChange}
          onInvalid={onRangeInvalid}
          today={today}
          error={rangeError}
        />
      </div>

      {role === "ACTING" && actingTargetOptions.length > 0 && (
        <div data-field="acting_for_appointment_id">
          <SelectField
            label={t("org.heads.actingFor")}
            placeholder={t("org.heads.actingForPlaceholder")}
            options={actingTargetOptions}
            value={actingForId}
            onChange={onActingForChange}
            required={false}
          />
        </div>
      )}

      <Field label={t("org.heads.memo")} required={null}>
        {(p) => (
          <TextInput
            {...p}
            maxLength={500}
            value={memo}
            onChange={(e) => onMemoChange(e.target.value)}
          />
        )}
      </Field>

      <div className={s.row}>
        {/* Pressable while incomplete: the press names each gap and moves focus to the first. */}
        <Button
          variant="primary"
          size="sm"
          pending={pending}
          aria-disabled={!canSubmit || undefined}
          onClick={() => {
            onSubmit();
            if (!canSubmit) focusGap();
          }}
        >
          {t("org.heads.submit")}
        </Button>
        <Button variant="ghost" size="sm" disabled={pending} onClick={onCancel}>
          {t("org.heads.cancel")}
        </Button>
      </div>
    </div>
  );
}

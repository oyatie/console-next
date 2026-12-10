// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { DateRangePicker, type DateRange } from "../../../ui/date-range/date-range-picker";
import { Field, TextInput } from "../../../ui/field/field";
import { SelectField, type SelectOption } from "../../../ui/select/select-field";
import { ServerPicker, type PickerOption } from "../../../ui/server-picker/server-picker";
import type { HeadRole } from "../api";
import s from "./head-appointments-panel.module.css";

type HeadAppointmentFormProps = {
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
  return (
    <div className={s.form}>
      <SelectField
        label={t("org.heads.role")}
        placeholder={t("org.heads.rolePlaceholder")}
        options={roleOptions}
        value={role}
        onChange={(next) => onRoleChange(next as HeadRole)}
      />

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
      />

      <DateRangePicker
        label={t("org.heads.period")}
        startLabel={t("org.heads.validFrom")}
        endLabel={t("org.heads.validTo")}
        required={role === "ACTING"}
        value={range}
        onChange={onRangeChange}
        onInvalid={onRangeInvalid}
        today={today}
        error={actingMissingEnd && submittedAttempt ? t("org.heads.actingRequiresEnd") : undefined}
      />

      {role === "ACTING" && actingTargetOptions.length > 0 && (
        <SelectField
          label={t("org.heads.actingFor")}
          placeholder={t("org.heads.actingForPlaceholder")}
          options={actingTargetOptions}
          value={actingForId}
          onChange={onActingForChange}
          required={false}
        />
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
        <Button variant="primary" size="sm" disabled={!canSubmit || pending} onClick={onSubmit}>
          {t("org.heads.submit")}
        </Button>
        <Button variant="ghost" size="sm" disabled={pending} onClick={onCancel}>
          {t("org.heads.cancel")}
        </Button>
      </div>
    </div>
  );
}

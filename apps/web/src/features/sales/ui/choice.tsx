// SPDX-License-Identifier: LicenseRef-Proprietary
import { t, type MessageId } from "@console/i18n";
import { Field } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";

import type { Code } from "../domain/choices";

export function Choice<T extends Code>({
  label,
  values,
  value,
  change,
  all = false,
}: {
  label: MessageId;
  values: readonly T[];
  value: T | "";
  change: (value: T | "") => void;
  all?: boolean;
}) {
  return (
    <Field label={t(label)} required={all ? null : true}>
      {(p) => (
        <SelectInput
          {...p}
          value={value}
          onChange={(e) => change(values.find((option) => option === e.target.value) ?? "")}
        >
          {all && <option value="">{t("sales.all")}</option>}
          {values.map((option) => (
            <option key={option} value={option}>
              {t(`sales.code.${option}`)}
            </option>
          ))}
        </SelectInput>
      )}
    </Field>
  );
}

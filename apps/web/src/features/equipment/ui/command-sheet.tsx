// SPDX-License-Identifier: LicenseRef-Proprietary
import { confirmed } from "../api/receipt";
import { Receipt } from "../../../ui/receipt/receipt";
import { fieldLabel } from "../present";
import { useState, type ReactNode } from "react";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Composer } from "../../../ui/composer/composer";
import type { ActionDescription } from "../../../ui/composer/actions";
import { Field, TextInput } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { fieldError, type InputField, type Values } from "../domain/fields";

type Props<T> = {
  title: string;
  subject: string;
  action: ActionDescription;
  fields: InputField[];
  initial?: Values;
  run: (data: Values, key: string) => Promise<T>;
  done: (out: T) => void;
  close: () => void;
  before?: ReactNode;
  danger?: boolean;
  disabled?: boolean;
  invalid?: (values: Values) => boolean;
};
export function EquipmentCommand<T>({
  title,
  subject,
  action,
  fields,
  initial,
  run,
  done,
  close,
  danger,
  disabled,
  invalid,
  before,
}: Props<T>) {
  const [values, set] = useState<Values>(initial ?? {});
  const [recordedKey, setRecordedKey] = useState<string>();
  const save = useCommand({
    run: (draft: Values, key: string) => confirmed(key, () => run(draft, key)),
    invalidates: ["/api/v1/equipment", "/api/v1/equipment-3r", "/api/v1/financial", "/api/v1/object-actions"],
    awaitFirstRead: true,
    onSuccess: (out) => (out.applied ? setRecordedKey(out.key) : done(out.value)),
  });
  if (recordedKey)
    return (
      <Composer open title={title} onClose={close} consequence={subject} action={action} locked>
        <Receipt state="recorded" message={t("equipment.recovered")} meta={recordedKey} />
      </Composer>
    );
  return (
    <Composer
      open
      title={title}
      action={action}
      consequence={subject}
      tone={danger ? "danger" : undefined}
      onClose={close}
      pending={save.isPending}
      error={save.error}
      notice={<CommandError error={save.error} />}
      incomplete={disabled || fieldError(fields, values) || invalid?.(values)}
      onSubmit={() => save.mutate(values)}
    >
      {before}
      {fields.map((f) => (
        <Field key={f.key} label={fieldLabel(f.key)} required={!f.optional}>
          {(props) =>
            f.kind === "select" ? (
              <SelectInput
                {...props}
                value={values[f.key] ?? ""}
                onChange={(e) => set({ ...values, [f.key]: e.target.value })}
              >
                <option value="">{t("equipment.select")}</option>
                {f.options?.map((o) => (
                  <option key={o.value} value={o.value}>
                    {o.label}
                  </option>
                ))}
              </SelectInput>
            ) : (
              <TextInput
                {...props}
                value={values[f.key] ?? ""}
                type={f.kind ?? "text"}
                maxLength={f.length}
                min={f.min}
                max={f.max}
                step={f.kind === "number" ? 1 : undefined}
                onChange={(e) => set({ ...values, [f.key]: e.target.value })}
              />
            )
          }
        </Field>
      ))}
    </Composer>
  );
}

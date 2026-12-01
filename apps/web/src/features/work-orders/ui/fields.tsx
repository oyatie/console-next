// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { DateInput } from "../../../ui/date/date-input";
import { Field, TextInput } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { code } from "../present";
import { val, type Command, type Values } from "../domain/forms";
import { fields } from "../domain/fields";
export function SimpleFields({
  kind,
  d,
  change,
}: {
  kind: Command;
  d: Values;
  change: (k: string, v: string) => void;
}) {
  return (
    <>
      {fields(kind).map((f) => (
        <Field key={f.key} label={t(`workOps.${f.key}`)} required={!f.optional}>
          {(p) =>
            f.options ? (
              <SelectInput {...p} value={val(d, f.key)} onChange={(e) => change(f.key, e.target.value)}>
                <option value="">{t("workOps.select")}</option>
                {f.options.map((o) => (
                  <option value={o} key={o}>
                    {code(o)}
                  </option>
                ))}
              </SelectInput>
            ) : f.type === "date" ? (
              <DateInput {...p} label={t(`workOps.${f.key}`)} value={d[f.key] ?? ""}
                onChange={value => change(f.key, value)} onDraftChange={value => change(f.key, value)} />
            ) : (
              <TextInput
                {...p}
                value={d[f.key] ?? ""}
                type={f.type ?? "text"}
                maxLength={2000}
                step={f.type === "number" ? "any" : undefined}
                onChange={(e) => change(f.key, e.target.value)}
              />
            )
          }
        </Field>
      ))}
    </>
  );
}

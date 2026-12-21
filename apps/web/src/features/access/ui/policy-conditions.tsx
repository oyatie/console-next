// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { Field, TextInput } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { editableKind, initial, type Condition, type Conditions } from "../domain/policy-conditions";
import s from "./access.module.css";

function options() {
  return [
    ["self", t("accessPolicies.condition.self")],
    ["owner", t("accessPolicies.condition.owner")],
    ["branch", t("accessPolicies.condition.branch")],
    ["legal_hold", t("accessPolicies.condition.hold")],
    ["roles", t("accessPolicies.condition.role")],
    ["clearance_keys", t("accessPolicies.condition.clearance")],
  ] as const;
}

export function PolicyConditions({ rows, onChange }: { rows: Conditions; onChange: (rows: Conditions) => void }) {
  return (
    <div className={s.stack}>
      {rows.map((row, index) => {
        const kind = editableKind(row);
        const replace = (next: Condition) => onChange(rows.map((current, i) => i === index ? next : current));
        const label = t(index ? "accessPolicies.condition.and" : "accessPolicies.condition.number", { n: index + 1 });
        if (!kind) return (
          <div key={index} role="group" aria-label={label}>
            <details>
              <summary>{t("accessPolicies.condition.locked", { n: index + 1 })}</summary>
              <code className={s.predicate}>{JSON.stringify(row)}</code>
            </details>
          </div>
        );
        return (
          <div key={index} className={s.stack} role="group" aria-label={label}>
            <Field label={label} required>
              {props => (
                <SelectInput {...props} value={kind} onChange={e => replace(initial(e.target.value))}>
                  {options().map(([id, name]) => <option key={id} value={id}>{name}</option>)}
                </SelectInput>
              )}
            </Field>
            {row.op !== "contains" && (
              <Field label={t("accessPolicies.condition.operator")} required>
                {props => (
                  <SelectInput {...props} value={row.op} onChange={e => replace({ ...row, op: e.target.value === "eq" ? "eq" : "ne" })}>
                    <option value="eq">{t("accessPolicies.condition.equal")}</option>
                    <option value="ne">{t("accessPolicies.condition.except")}</option>
                  </SelectInput>
                )}
              </Field>
            )}
            {kind === "legal_hold" && (
              <Field label={t("accessPolicies.condition.value")} required>
                {props => (
                  <SelectInput {...props} value={String(row.value.value)} onChange={e => replace({ ...row, value: { kind: "bool", value: e.target.value === "true" } })}>
                    <option value="true">{t("accessPolicies.condition.held")}</option>
                    <option value="false">{t("accessPolicies.condition.released")}</option>
                  </SelectInput>
                )}
              </Field>
            )}
            {row.value.kind === "literal" && (
              <Field label={t("accessPolicies.condition.value")} required>
                {props => <TextInput {...props} value={String(row.value.value)} onChange={e => replace({ ...row, value: { kind: "literal", value: e.target.value } })} />}
              </Field>
            )}
            <div>
              <Button size="sm" variant="ghost" onClick={() => onChange(rows.filter((_, i) => i !== index))}>
                {t("accessPolicies.condition.remove", { n: index + 1 })}
              </Button>
            </div>
          </div>
        );
      })}
      <div>
        <Button size="sm" variant="secondary" onClick={() => onChange([...rows, initial("self")])}>
          {t("accessPolicies.condition.add")}
        </Button>
      </div>
    </div>
  );
}

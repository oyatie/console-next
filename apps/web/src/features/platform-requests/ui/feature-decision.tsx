// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Field } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import type { Draft, RequestEvent } from "../api";

type Decision = NonNullable<Draft["disposition"]>;
const labels = {
  IN_REVIEW: "cases.inReview",
  PLANNED: "cases.planned",
  DELIVERED: "cases.delivered",
  NOT_PLANNED: "cases.notPlanned",
} as const satisfies Record<Decision, string>;

const decisions = Object.keys(labels) as Decision[];

export function DecisionField({ required, value, onChange, disabled }: {
  required: boolean;
  value: Decision | undefined;
  onChange: (decision?: Decision) => void;
  disabled: boolean;
}) {
  return (
    <Field required={required} label={t("cases.decision")}>{props =>
      <SelectInput {...props} value={value ?? ""} disabled={disabled}
        onChange={event => onChange(decisions.find(decision => decision === event.target.value))}>
        <option value="">{t("cases.keepDecision")}</option>
        {decisions.map(decision => <option key={decision} value={decision}>{t(labels[decision])}</option>)}
      </SelectInput>}
    </Field>
  );
}

export function FeatureDecision({ event, latest }: { event: RequestEvent; latest: boolean }) {
  const explicit = event.vendor && event.disposition;
  const decision = explicit || (latest && event.last_disposition);
  // A later server may send a decision this build does not know.
  if (event.category !== "FEATURE" || !decision || !Object.hasOwn(labels, decision)) return null;
  return (
    <div className="t-strong">
      {t(explicit ? "cases.recordedDecision" : "cases.lastDecision", { decision: t(labels[decision as Decision]) })}
    </div>
  );
}

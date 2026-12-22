// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { authzQuery } from "../../../reference/authz/api";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { Field, TextInput } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { simulatePolicyDecision, type PolicyDraftRecord, type PolicySimulationOutcome } from "../api/policy";
import { policyEffectLabel } from "../present";
import s from "./access.module.css";

const entries = (input: string) => [...new Set(input.split(",").map(item => item.trim()).filter(Boolean))];

function Decision({ label, result }: { label: string; result: PolicySimulationOutcome }) {
  const errors = result.errors ?? [];
  return (
    <Banner tone={errors.length || result.effect !== "allow" ? "warn" : "ok"}>
      <strong>{label}</strong>
      <div>{errors.length ? t("accessPolicies.sim.inconclusive") : t("accessPolicies.sim.result", { effect: policyEffectLabel(result.effect) })}</div>
      {errors.length > 0 && (
        <details>
          <summary>{t("accessCheck.errors")}</summary>
          {errors.map((error, i) => <div key={i} className={s.predicate}><code>{error}</code></div>)}
        </details>
      )}
      {result.determining_policies?.map(policy => <div key={policy}><code>{policy}</code></div>)}
    </Banner>
  );
}

export function PolicySimulation({ draft, account, disabled, reload }: {
  draft: PolicyDraftRecord; account?: string; disabled: boolean; reload: () => void;
}) {
  const authz = useQuery(authzQuery);
  const [fields, setFields] = useState({ subject: "", roles: "", keys: "", id: "", owner: "", branch: "", hold: "" });
  const input = (name: keyof typeof fields, label: string, required = false) => (
    <Field label={label} required={required}>
      {props => <TextInput {...props} value={fields[name]} onChange={event => setFields({ ...fields, [name]: event.target.value })} />}
    </Field>
  );
  const subject = fields.subject.trim() || account || "";
  const org = authz.data?.org_id ?? "";
  const scenario = {
    subject: { user_id: subject, org, roles: entries(fields.roles), clearance_keys: entries(fields.keys) },
    action: draft.normalized_row?.action ?? "",
    resource: {
      resource_type: draft.normalized_row?.resource_type ?? "",
      resource_id: fields.id.trim(),
      ...(fields.owner.trim() && { owner: fields.owner.trim() }),
      ...(fields.branch.trim() && { branch: fields.branch.trim() }),
      ...(fields.hold && { legal_hold: fields.hold === "true" }),
    },
  };
  const revision = JSON.stringify([draft.id, draft.updated_at, scenario]);
  const comparison = useCommand({
    run: async () => {
      const { baseline, outcome } = await simulatePolicyDecision({ ...scenario, include_draft_id: draft.id });
      const pair = baseline && baseline.version === draft.updated_at
        ? { current: baseline.current, proposed: outcome } : null;
      return { revision, pair };
    },
  });
  const result = !disabled && comparison.data?.revision === revision ? comparison.data : null;
  return (
    <Card title={t("accessPolicies.draft.simulate")}>
      <div className={s.stack}>
        <div className={s.two}>
          {input("subject", t("accessPolicies.sim.subjectUser"))}
          {input("id", t("accessPolicies.sim.resourceId"), true)}
          {input("roles", t("accessPolicies.sim.roles"))}
          {input("keys", t("accessPolicies.sim.keys"))}
          {input("owner", t("accessPolicies.condition.owner"))}
          {input("branch", t("accessPolicies.condition.branch"))}
          <Field label={t("accessPolicies.condition.hold")} required={false}>
            {props => (
              <SelectInput {...props} value={fields.hold} onChange={event => setFields({ ...fields, hold: event.target.value })}>
                <option value="">{t("accessPolicies.sim.absent")}</option>
                <option value="true">{t("accessPolicies.condition.held")}</option>
                <option value="false">{t("accessPolicies.condition.released")}</option>
              </SelectInput>
            )}
          </Field>
        </div>
        <CommandError error={comparison.error ?? authz.error} />
        <div>
          <Button size="sm" variant="secondary" disabled={disabled || !org || !subject || !fields.id.trim() || !scenario.action || !scenario.resource.resource_type}
            pending={comparison.isPending} onClick={() => comparison.mutate(undefined)}>
            {t("accessPolicies.draft.simulate")}
          </Button>
        </div>
        {result && (result.pair ? (
          <div className={s.two} role="status">
            <Decision label={t("accessPolicies.sim.current")} result={result.pair.current} />
            <Decision label={t("accessPolicies.sim.proposed")} result={result.pair.proposed} />
          </div>
        ) : (
          <div role="alert" className={s.actions}>
            {t("accessPolicies.sim.outdated")}
            <Button onClick={() => { comparison.reset(); reload(); }}>{t("accessPolicies.sim.reload")}</Button>
          </div>
        ))}
      </div>
    </Card>
  );
}

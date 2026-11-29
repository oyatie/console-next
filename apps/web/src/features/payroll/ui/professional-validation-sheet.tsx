// SPDX-License-Identifier: LicenseRef-Proprietary
import { useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { Link } from "@tanstack/react-router";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { Checks } from "../../../ui/choice/checks";
import { Composer } from "../../../ui/composer/composer";
import { Field, TextInput } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { SelectInput } from "../../../ui/field/select-input";
import { payrollLifecycleError } from "../present";
import { professionalReview, recordProfessionalReview, type ProfessionalCommand, type ProfessionalGate } from "../api";

function blankRecord(date: string, version: string) {
  return JSON.stringify(
    {
      rate_table_version: version,
      official_source_urls: [],
      professional_validation: {
        reviewer_kind: "",
        reviewer_reference: "",
        reviewed_on: "",
        artifact_sha256: "",
      },
      golden_cases: [
        {
          case_id: "",
          rate_table_version: version,
          professionally_validated: false,
          pay_date: date,
          monthly_gross_pay_won: null,
          nts_tax_row: { table_version: "", monthly_income_tax_won: null, local_income_tax_won: null },
          expected_total_employee_deductions_won: null,
        },
      ],
    },
    null,
    2,
  );
}

function readProfessionalRecord(text: string): ProfessionalGate | undefined {
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    return undefined;
  }
  if (!value || typeof value !== "object" || !("rate_table_version" in value) ||
      typeof value.rate_table_version !== "string" || !("official_source_urls" in value) ||
      !Array.isArray(value.official_source_urls) || !("golden_cases" in value) ||
      !Array.isArray(value.golden_cases) || !value.golden_cases.length ||
      !("professional_validation" in value) || !value.professional_validation ||
      typeof value.professional_validation !== "object") return undefined;
  return value as ProfessionalGate;
}

export function ProfessionalValidationSheet({ run, onClose }: { run: string; onClose: () => void }) {
  const q = useQuery(professionalReview(run));
  const view = q.data;
  const latest = view?.latest;
  const [choice, setChoice] = useState<ProfessionalCommand["action"]>();
  const [code, setCode] = useState("");
  const [record, setRecord] = useState<string>();
  const [observed, setObserved] = useState("");
  const [fileError, setFileError] = useState(false);
  const [checked, setChecked] = useState<string[]>([]);
  const [reason, setReason] = useState("");
  const sequence = useRef(0);
  const action = choice ?? (latest?.can_review ? "APPROVE" : "PROPOSE");
  const text = record ?? (view ? blankRecord(view.pay_date, view.rate_table_version) : "");
  const parsed = readProfessionalRecord(text);
  async function compare(file?: File) {
    const n = ++sequence.current;
    setObserved("");
    setFileError(false);
    if (!file) return;
    try {
      if (!file.size || file.size > 32 * 1024 * 1024) throw new Error();
      const buf = await crypto.subtle.digest("SHA-256", await file.arrayBuffer());
      if (sequence.current === n)
        setObserved(Array.from(new Uint8Array(buf), (b) => b.toString(16).padStart(2, "0")).join(""));
    } catch {
      if (sequence.current === n) setFileError(true);
    }
  }
  const expected = (action === "PROPOSE" ? parsed : latest?.gate)?.professional_validation?.artifact_sha256;
  const matching = Boolean(observed && typeof expected === "string" && observed === expected.toLowerCase());
  const cmd = useCommand({
    run: (input: ProfessionalCommand, key) => recordProfessionalReview(run, input, key),
    invalidates: ["/api/v1/payroll"],
    awaitFirstRead: true,
    announce: () => t("payrollReview.saved"),
    onSuccess: onClose,
  });
  function intent(): ProfessionalCommand | undefined {
    if (!view?.calculation_version) return;
    if (action === "PROPOSE" && code.trim() && parsed && matching)
      return {
        action,
        expected_revision: latest?.revision ?? 0,
        calculation_version: view.calculation_version,
        pay_date: view.pay_date,
        evidence_code: code.trim(),
        gate: parsed,
      };
    if (!latest?.can_review) return;
    if (action === "APPROVE" && matching && checked.includes("match"))
      return { action, proposal_id: latest.id, matches_professional_record: true, observed_sha256: observed };
    if (action === "REJECT" && reason.trim()) return { action, proposal_id: latest.id, reason: reason.trim() };
  }
  const input = intent();
  return (
    <Composer
      open
      title={t("payrollReview.title")}
      action={{
        kind: "payrollRun",
        mode: action === "APPROVE" ? "approve" : action === "REJECT" ? "reject" : "record",
      }}
      onClose={onClose}
      pending={cmd.isPending}
      dirty={Boolean(code || record || observed || reason)}
      error={cmd.error}
      notice={<CommandError error={cmd.error} own={payrollLifecycleError} />}
      blocked={input ? undefined : { reason: t("payrollReview.required") }}
      onSubmit={() => {
        if (input) cmd.mutate(input);
      }}
    >
      <QueryState q={q} layout="list">
        {(v) => (
          <>
            <p>
              {v.latest
                ? t(`payrollReview.state.${v.latest.action}`)
                : t(v.legacy_record ? "payrollReview.legacy" : "payrollReview.empty")}
            </p>
            {v.latest && (
              <details open={v.latest.can_review}>
                <summary>
                  {v.latest.evidence_code} · {v.latest.pay_date}
                </summary>
                {v.latest.reason && <p>{v.latest.reason}</p>}
                <pre>{JSON.stringify(v.latest.gate, null, 2)}</pre>
              </details>
            )}
            <Link to="/audit/evidence">{t("payrollReview.vault")}</Link>
            <Field required label={t("payrollReview.action")}>
              {(props) => (
                <SelectInput
                  {...props}
                  value={action}
                  onChange={(e) => {
                    setChoice(e.target.value as ProfessionalCommand["action"]);
                    setChecked([]);
                    setObserved("");
                    sequence.current++;
                  }}
                >
                  <option value="PROPOSE">{t("payrollReview.propose")}</option>
                  {v.latest?.can_review && (
                    <>
                      <option value="APPROVE">{t("payrollReview.approve")}</option>
                      <option value="REJECT">{t("payrollReview.reject")}</option>
                    </>
                  )}
                </SelectInput>
              )}
            </Field>
            {action === "PROPOSE" && (
              <>
                <Field required label={t("payrollReview.evidenceCode")}>
                  {(props) => <TextInput {...props} value={code} onChange={(e) => setCode(e.target.value)} />}
                </Field>
                <Field required label={t("payrollReview.record")} example={t("payrollReview.inputsHelp")}
                  error={record !== undefined && !parsed ? t("payrollReview.invalidRecord") : undefined}>
                  {(props) => (
                    <TextArea {...props} rows={12} value={text} onChange={(e) => setRecord(e.target.value)} />
                  )}
                </Field>
              </>
            )}
            {action !== "REJECT" && (
              <Field
                required
                label={t("payrollReview.file")}
                example={t("payrollReview.fileHelp")}
                error={fileError || Boolean(observed && !matching) ? t("payrollReview.digestMismatch") : undefined}
              >
                {(props) => (
                  <TextInput {...props} key={action} type="file" onChange={(e) => void compare(e.target.files?.[0])} />
                )}
              </Field>
            )}
            {action === "APPROVE" && (
              <Checks
                label={t("payrollReview.approve")}
                items={[{ id: "match", label: t("payrollReview.attest") }]}
                value={checked}
                onChange={setChecked}
              />
            )}
            {action === "REJECT" && (
              <Field required label={t("payrollReview.reason")}>
                {(props) => (
                  <TextArea {...props} maxLength={2000} value={reason} onChange={(e) => setReason(e.target.value)} />
                )}
              </Field>
            )}
          </>
        )}
      </QueryState>
    </Composer>
  );
}

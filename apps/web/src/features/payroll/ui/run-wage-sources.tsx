// SPDX-License-Identifier: LicenseRef-Proprietary
import { useRef, type SyntheticEvent } from "react";
import { t } from "@console/i18n";
import { fmtClock } from "@console/i18n/format";
import { downloadCsv } from "../../../lib/csv-download";
import { Button } from "../../../ui/button/button";
import { Field, TextInput } from "../../../ui/field/field";
import { RegisterPreview } from "./register-preview";
import type { PayrollLineSummary } from "../domain/run-register";
import { parseWageSheet, sourceHeaders, type WageSource } from "../domain/wage-source-sheet";
import s from "./payroll-console.module.css";

/** `file` is what the rows, or the row in error, were read from. */
export type SourceSelection = { rows?: WageSource[]; message?: string; error?: string; file?: { name: string; at: string } };

/** The browser reports no change when a corrected file is chosen again under its own name, unless the field is empty by then. */
const empty = (e: SyntheticEvent<HTMLInputElement>) => { e.currentTarget.value = ""; };

export function RunWageSources({ lines, selection, onChange }: {
  lines: PayrollLineSummary[]; selection: SourceSelection; onChange: (next: SourceSelection) => void;
}) {
  const current = useRef(0);
  const readFile = async (chosen?: File) => {
    const request = ++current.current;
    if (!chosen) return onChange({});
    if (!chosen.name.toLowerCase().endsWith(".csv") || chosen.size > 1048576) return onChange({ error: t("payrollRun.source.fileError") });
    onChange({ message: t("payrollRun.source.reading") });
    try {
      const parsed = parseWageSheet(await chosen.text());
      const file = { name: chosen.name, at: new Date().toISOString() };
      if (request === current.current) onChange("rows" in parsed ? { rows: parsed.rows, file }
        : { error: t("payrollRun.source.rowError", { row: parsed.invalidRow }), file });
    } catch {
      if (request === current.current) onChange({ error: t("payrollRun.source.fileError") });
    }
  };
  const template = () => downloadCsv("payroll-wage-sources.csv", sourceHeaders, lines.filter(line => line.employee_id).map(line =>
    sourceHeaders.map(key => key === "employee_id" ? line.employee_id! : key === "employee_number" ? line.employee_number ?? ""
      : key === "legal_entity_id" ? line.legal_entity_id ?? "" : key === "workplace_id" ? line.workplace_id ?? ""
      : key === "expected_revision" ? line.wage_source_revision ?? 0 : "")));
  // With its seconds, so a file read again a moment later says so.
  const read = selection.file && t("payrollRun.source.read", { name: selection.file.name, time: `${fmtClock(selection.file.at)}:${selection.file.at.slice(17, 19)}` });
  return <>
    <Button variant="secondary" onClick={template}>{t("payrollRun.source.template")}</Button>
    <Field label={t("payrollRun.source.label")} required={false} hint={selection.message ?? (selection.rows ? `${read} · ${t("payrollRun.source.ready", { count: selection.rows.length })}` : read ?? t("payrollRun.source.hint"))} error={selection.error}>
      {props => <TextInput {...props} type="file" className={s.fileField} accept=".csv,text/csv" onClick={empty} onDrop={empty} onChange={e => void readFile(e.target.files?.[0])} />}
    </Field>
    <details>
      <summary>{t("payrollRun.source.guide")}</summary>
      <ul>
        <li>{t("payrollRun.source.guide.tax")}</li>
        <li>{t("payrollRun.source.guide.overtime")}</li>
        <li>{t("payrollRun.source.guide.employer")}</li>
      </ul>
    </details>
    {selection.rows?.length ? <RegisterPreview rows={selection.rows} /> : null}
  </>;
}

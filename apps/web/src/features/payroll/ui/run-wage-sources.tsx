// SPDX-License-Identifier: LicenseRef-Proprietary
import { useRef } from "react";
import { t } from "@console/i18n";
import { downloadCsv } from "../../../lib/csv-download";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import { Field, TextInput } from "../../../ui/field/field";
import { RegisterPreview } from "./register-preview";
import type { PayrollLineSummary } from "../domain/run-register";
import { parseWageSheet, sourceHeaders, type WageSource } from "../domain/wage-source-sheet";

export type SourceSelection = { rows?: WageSource[]; message?: string; error?: string };

export function RunWageSources({ lines, selection, onChange }: {
  lines: PayrollLineSummary[]; selection: SourceSelection; onChange: (next: SourceSelection) => void;
}) {
  const current = useRef(0);
  const count = selection.rows?.reduce((sum, row) => sum + (row.payroll.earnings?.items.length ?? 0), 0) ?? 0;
  const readFile = async (file?: File) => {
    const request = ++current.current;
    if (!file) return onChange({});
    if (!file.name.toLowerCase().endsWith(".csv") || file.size > 1048576) return onChange({ error: t("payrollRun.source.fileError") });
    onChange({ message: t("payrollRun.source.reading") });
    try {
      const parsed = parseWageSheet(await file.text());
      if (request === current.current) onChange("rows" in parsed ? { rows: parsed.rows }
        : { error: t("payrollRun.source.rowError", { row: parsed.invalidRow }) });
    } catch {
      if (request === current.current) onChange({ error: t("payrollRun.source.fileError") });
    }
  };
  const template = () => downloadCsv("payroll-wage-sources.csv", sourceHeaders, lines.filter(line => line.employee_id).map(line =>
    sourceHeaders.map(key => key === "employee_id" ? line.employee_id! : key === "employee_number" ? line.employee_number ?? ""
      : key === "legal_entity_id" ? line.legal_entity_id ?? "" : key === "workplace_id" ? line.workplace_id ?? ""
      : key === "expected_revision" ? line.wage_source_revision ?? 0 : "")));
  return <>
    <Button variant="secondary" onClick={template}>{t("payrollRun.source.template")}</Button>
    <Banner tone="info">{count ? t("payrollRun.source.items", { count }) : t("payrollRun.source.earnings")}</Banner>
    <Field label={t("payrollRun.source.label")} required={false} hint={selection.message ?? (selection.rows ? t("payrollRun.source.ready", { count: selection.rows.length }) : t("payrollRun.source.hint"))} error={selection.error}>
      {props => <TextInput {...props} type="file" accept=".csv,text/csv" onChange={e => void readFile(e.target.files?.[0])} />}
    </Field>
    {selection.rows?.length ? <RegisterPreview rows={selection.rows} /> : null}
  </>;
}

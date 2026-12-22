// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { operationAccess } from "../../../reference/authz/domain/operation-access";
import { ScopedRegister } from "./scoped-register";
import { useParams, useSearch } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { Chip } from "../../../ui/chip";
import { KeyValue } from "../../../ui/key-value/key-value";
import { StepLine } from "../../../ui/step-line/step-line";
import { type PayGroup, type PayrollRun } from "../api";
import { runStatus, runStages } from "../present";
import { RunConsole } from "./run-console";

export function PayrollRunPage() {
  const { id } = useParams({ from: "/app/payroll/runs/$id" });
  const { workplace } = useSearch({ from: "/app/payroll/runs/$id" });
  const access = useQuery(myAccessQuery);
  if (!access.data) return null;
  if (accessRefusal(access.data, operationAccess["GET /api/v1/payroll/pay-groups"])) return <ScopedRegister key={id + (workplace ?? "")} id={id} workplace={workplace} />;
  return <RunConsole id={id} scope={{ workplaceId: workplace }} />;
}

export function RunHeader({ run, group, entity }: { run: PayrollRun; group?: PayGroup; entity?: string | null }) {
  return <div className="form">
    <KeyValue readOnly items={[
      { key: "entity", label: t("payroll.entity"), value: entity ?? t("payroll.entityUnnamed") },
      { key: "group", label: t("payroll.group"), value: group?.name ?? t("payroll.rule.unknown") },
      { key: "period", label: t("payroll.period"), value: `${fmtDate(run.period_start)} – ${fmtDate(run.period_end)}` },
      { key: "status", label: t("payroll.status"), value: <Chip>{runStatus(run.status)}</Chip> },
    ]} />
    <StepLine label={t("payroll.stages.title")} steps={runStages(run.status).map(step => ({ ...step, label: t(`payroll.stage.${step.key}`) }))} />
  </div>;
}

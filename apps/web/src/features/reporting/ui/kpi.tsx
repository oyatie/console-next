// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { todayKst } from "../../../lib/pure/today";
import { Button } from "../../../ui/button/button";
import { DateField } from "../../../ui/date/date-field";
import { EmptyState } from "../../../ui/empty-state";
import { KeyValue } from "../../../ui/key-value/key-value";
import { LongTable } from "../../../ui/long-table/long-table";
import { RegisterTotals } from "../../../ui/patterns/register-totals";
import { kpiQuery, type Report, type Rollup } from "../api";
import s from "./reports.module.css";

const keyOf = (r: Rollup) => r.scope.id ? `${r.scope.kind}:${r.scope.id}` : r.scope.kind;
const scopeName = (r: Rollup) => r.scope_display_name || t(`reports.${r.scope.kind}`);
const percent = (v: number | null) => v === null ? t("reports.missing") : t("reports.percent", { n: fmtNumber(v / 100) });
const seconds = (v: number | null) => v === null ? t("reports.missing") : t("reports.seconds", { n: fmtNumber(v) });

function facts(r: Rollup, report: Report) {
  const absent = new Set(report.unavailable_metrics.map(metric => metric.metric));
  const metrics = [
    ["completed", "completed_count", fmtNumber(r.completed_count)], ["response", "average_response_speed", seconds(r.average_response_seconds)],
    ["duration", "completion_duration_and_due_compliance", seconds(r.average_completion_seconds)], ["due", "completion_duration_and_due_compliance", percent(r.target_due_compliance_bps)],
    ["revisits", "revisit_rate", percent(r.revisit_rate_bps)], ["delays", "delay_rate_and_reason_distribution", percent(r.delay_rate_bps)],
    ["inspectionDue", "inspection_plan_completion_rate", fmtNumber(r.inspection_schedule_due_count)], ["inspectionDone", "inspection_plan_completion_rate", fmtNumber(r.inspection_schedule_completed_count)],
    ["inspectionRate", "inspection_plan_completion_rate", percent(r.inspection_plan_completion_bps)], ["dispatch", "p1_acceptance_rate", fmtNumber(r.p1_dispatch_count)],
    ["accepted", "p1_acceptance_rate", fmtNumber(r.p1_accepted_count)], ["acceptance", "p1_acceptance_rate", percent(r.p1_acceptance_bps)],
  ] as const;
  return [...metrics.map(([key, metric, value]) => ({ key, label: t(`reports.${key}`), value: absent.has(metric) ? t("reports.missing") : value })),
    { key: "approved", label: t("reports.approved"), value: fmtNumber(r.approved_report_count) },
    { key: "points", label: t("reports.points"), value: fmtNumber(r.weighted_completed_points) },
    ...Object.entries(r.delay_reason_distribution).map(([reason, count]) => ({ key: `delay:${reason}`, label: `${t("reports.reasons")} · ${reason}`, value: fmtNumber(count) })),
  ];
}

export function KpiReport() {
  const today = todayKst();
  const [start, setStart] = useState(today.slice(0, 7) + "-01");
  const tomorrow = new Date(Date.parse(today + "T00:00:00Z") + 86400000).toISOString().slice(0, 10);
  const [end, setEnd] = useState(tomorrow);
  const [badStart, setBadStart] = useState(false);
  const [badEnd, setBadEnd] = useState(false);
  const [period, setPeriod] = useState(`${start}..${end}`);
  const [selected, select] = useState("company");
  const query = useQuery(kpiQuery(period, "company"));
  const rows = query.data?.rollups ?? [];
  const row = rows.find(r => keyOf(r) === selected) ?? rows[0];
  const unavailable = query.data?.unavailable_metrics ?? [];
  const title = t("reports.kpi");
  return <RegisterTotals q={query} head={{ title, titleId: "report-kpi" }}
    toolbar={<div className={s.fields}><DateField label={t("reports.start")} required value={start} onInvalid={setBadStart} onChange={setStart} today={today} />
      <DateField label={t("reports.end")} required value={end} onInvalid={setBadEnd} onChange={setEnd} today={today} />
      <Button disabled={badStart || badEnd || !start || !end || end <= start} onClick={() => { setPeriod(`${start}..${end}`); select("company"); }}>{t("reports.apply")}</Button></div>}
    totals={query.data && t("reports.window", { start: query.data.period.start.slice(0, 10), end: query.data.period.end.slice(0, 10) })}
    register={<LongTable label={t("reports.scopeRows")} rows={rows} rowId={keyOf} onRowAction={select} activeRowId={row && keyOf(row)}
      total={rows.length} hasMore={false} onLoadMore={() => {}} empty={<EmptyState title={t("reports.none")} reason={null} />}
      columns={[{ id: "scope", header: t("reports.scope"), rowHeader: true, card: "title", cell: scopeName },
        { id: "completed", header: t("reports.completed"), card: "fact", cell: r => unavailable.some(x => x.metric === "completed_count") ? t("reports.missing") : fmtNumber(r.completed_count) },
        { id: "approved", header: t("reports.approved"), card: "fact", cell: r => fmtNumber(r.approved_report_count) }]} />}
    preview={row && query.data && <KeyValue label={scopeName(row)} items={facts(row, query.data)} />}
    blockers={unavailable.length > 0 && <KeyValue label={t("reports.missingMetrics")} items={unavailable.map(item => ({
      key: item.metric, label: t(`consulting.metric.${item.metric}`), value: `${item.source_domain} · ${item.reason}`,
    }))} />} />;
}

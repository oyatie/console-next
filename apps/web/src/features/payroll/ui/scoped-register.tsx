// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { freshOnOpen } from "../../../lib/query";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { Button } from "../../../ui/button/button";
import { StatRow } from "../../../ui/key-value/key-value";
import { LongTable } from "../../../ui/long-table/long-table";
import { ListRecord } from "../../../ui/patterns/list-record";
import { RegisterTotals } from "../../../ui/patterns/register-totals";
import { payrollRunQuery, payrollRunsPages, type PayrollRun } from "../api";
import { fmtWon, runStatus } from "../present";
import type { PayrollHomeFilters } from "./payroll-home-console";

function runLabel(run: PayrollRun) {
  const kind = run.kind ? t(`payroll.create.kind.${run.kind}`) : t("payroll.runName");
  return <>{kind} · {fmtDate(run.period_start)} – {fmtDate(run.period_end)} · <bdi>{run.id.slice(0, 8)}</bdi></>;
}

// Read directly from the scoped register. Group, rate and setup reads each require broader access.
export function ScopedRuns({ filters }: { filters: PayrollHomeFilters }) {
  const active = useReleaseToggle("payroll-home-filters") ? filters : {};
  const query = payrollRunsPages({
    legal_entity_id: active.entity, workplace_id: active.workplace,
    attribution_month: active.month, sensitive_only: active.sensitive,
  });
  const q = freshOnOpen(useInfiniteQuery({ ...query, refetchOnMount: "always", gcTime: 0 }));
  const rows = q.data?.pages.flatMap(page => page.items) ?? [];
  return <ListRecord
    q={q}
    head={{ title: t("payroll.title"), titleId: "scoped-runs-title" }}
    notes={t("payroll.scope.runs")}
    list={<LongTable
      rows={rows} total={q.data?.pages[0]?.total ?? 0} rowId={run => run.id}
      label={t("payroll.title")} empty={t("payroll.noRuns")} mobileLayout="compact"
      hasMore={q.hasNextPage} loadingMore={q.isFetchingNextPage} onLoadMore={() => void q.fetchNextPage()}
      columns={[
        { id: "run", header: t("payroll.runName"), card: "title", rowHeader: true,
          cell: run => <Link to="/payroll/runs/$id" params={{ id: run.id }} search={{ workplace: active.workplace }}>
            {runLabel(run)}
          </Link> },
        { id: "date", header: t("payroll.create.payDate"), card: "fact", cell: run => fmtDate(run.pay_date) },
        { id: "status", header: t("payroll.status"), card: "status", cell: run => runStatus(run.status) },
      ]}
    />}
    foot={q.hasNextPage && <Button disabled={q.isFetchingNextPage} onClick={() => void q.fetchNextPage()}>{t("common.more")}</Button>}
  />;
}

const amount = (value?: number | null) => value == null ? t("payroll.employee.notComputed") : fmtWon(value);
const pageSize = 50;

export function ScopedRegister({ id, workplace }: { id: string; workplace?: string }) {
  const [offset, setOffset] = useState(0);
  const query = payrollRunQuery(id, { offset, limit: pageSize, workplace_id: workplace });
  const q = freshOnOpen(useQuery({ ...query, refetchOnMount: "always", gcTime: 0 }));
  const detail = q.data;
  const lines = detail?.lines ?? [];
  const total = detail?.lines_total ?? 0;
  const end = offset + lines.length;
  const calc = detail?.calculation;
  return <RegisterTotals
    q={q}
    head={{
      title: t("payroll.runName"), titleId: "scoped-register-title",
      recordTitle: detail && runLabel(detail.run),
      filters: <Link to="/payroll" search={{ workplace }}>{t("payroll.title")}</Link>,
    }}
    notes={t("payroll.scope.register")}
    totals={detail && <StatRow label={t("payroll.title")} items={[
      { key: "gross", label: t("payroll.run.statGross"), value: amount(calc?.total_gross_won) },
      { key: "deductions", label: t("payroll.run.statDeductions"), value: amount(calc?.total_deductions_won) },
      { key: "net", label: t("payroll.run.statNet"), value: amount(calc?.total_net_won) },
      // The server's count, never the loaded page's: without a calculation, every line is uncalculated.
      { key: "notComputed", label: t("payroll.employee.notComputed"), value: t("payroll.run.personCount", { count: calc?.blocked_lines ?? total }) },
    ]} />}
    register={<LongTable
      rows={lines} total={total} hasMore={false} onLoadMore={() => undefined} rowId={line => line.id} mobileLayout="compact"
      label={t("payroll.runName")} empty={t("payroll.run.noMatch")}
      columns={[
        { id: "name", header: t("payroll.run.col.name"), card: "title", rowHeader: true,
          cell: line => <>{line.employee_display_name} {line.employee_number}</> },
        { id: "gross", header: t("payroll.run.col.grossTotal"), card: "fact", cell: line => amount(line.gross_won) },
        { id: "deductions", header: t("payroll.run.col.deductionsTotal"), card: "fact", cell: line => amount(line.total_deductions_won) },
        { id: "net", header: t("payroll.run.col.netPay"), card: "fact", cell: line => amount(line.net_won) },
      ]}
    />}
    foot={detail && (total > pageSize || offset > 0) && <>
      <Button disabled={!offset} onClick={() => setOffset(Math.max(0, offset - pageSize))}>
        {t("payroll.run.prevPage", { count: pageSize })}
      </Button>
      {lines.length > 0 && t("payroll.run.range", { from: offset + 1, to: end, total })}
      <Button disabled={!lines.length || end >= total} onClick={() => setOffset(end)}>
        {t("payroll.run.nextPage", { count: Math.min(pageSize, Math.max(0, total - end)) })}
      </Button>
    </>}
  />;
}

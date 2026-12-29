// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { QueryState } from "../../../lib/react/query-state";
import { buttonClass } from "../../../ui/button/button-class";
import { Card } from "../../../ui/card/card";
import { Chip } from "../../../ui/chip";
import { KeyValue } from "../../../ui/key-value/key-value";
import { Pager } from "../../../ui/pager";
import { Table } from "../../../ui/table";
import { payrollPayslipDeliveryQuery } from "../api";
import type { PayrollRunDetail } from "../domain/run-register";
import { UnlinkedRecipients, UnpaidHeld } from "./run-delivery-unlinked";
import { UnpaidByBankFile } from "./run-unpaid-transfers";
import s from "./payroll-console.module.css";

const PAGE_SIZE = 50;

/** How the run was paid: its transfer, whom the bank file leaves out, and whose payslips went out. */
export function RunDeliveryPane({ detail }: { detail: PayrollRunDetail }) {
  const [offset, setOffset] = useState(0);
  const delivery = useQuery(payrollPayslipDeliveryQuery(detail.run.id, { offset, limit: PAGE_SIZE }));
  return (
    <div className={s.paneDetail}>
      {detail.disbursement && (
        <Card title={t("payrollRun.delivery.title")}>
          <KeyValue
            density="dense"
            label={t("payrollRun.delivery.title")}
            items={[
              {
                key: "status",
                label: t("payrollRun.disbursement.statusLabel"),
                value: (
                  <Chip tone={detail.disbursement.status === "PAID" ? "ok" : detail.disbursement.status === "FAILED" ? "danger" : "info"}>
                    {t(`payrollRun.disbursement.status.${detail.disbursement.status}`)}
                  </Chip>
                ),
              },
              { key: "scheduled", label: t("payrollRun.disbursement.scheduledAt"), value: fmtDateTime(detail.disbursement.scheduled_at) },
              ...(detail.disbursement.attested_at
                ? [{ key: "attested", label: t("attendance.close.pane.attestedAt"), value: fmtDateTime(detail.disbursement.attested_at) }]
                : []),
            ]}
          />
        </Card>
      )}
      <UnpaidByBankFile summary={detail.bank_transfer} />
      <QueryState q={delivery} compact>
        {(summary) => (
          <>
            <UnlinkedRecipients people={summary.unlinked_employees ?? []} />
            <UnpaidHeld people={summary.unpaid_held ?? []} />
            <Card title={summary.total ? t("payrollRun.delivery.issuedCount", { issued: summary.issued, acknowledged: summary.acknowledged }) : t("payrollRun.delivery.empty")}>
              {summary.items.length > 0 && (
                <Table
                  label={t("payrollRun.delivery.title")}
                  rows={summary.items}
                  rowId={(item) => item.inbox_doc_id}
                  density="compact"
                  mobileLayout="compact"
                  columns={[
                    {
                      header: t("payroll.run.col.name"),
                      card: "title",
                      cell: (item) => item.employee_display_name,
                    },
                    { header: t("attendance.close.closedAt"), card: "fact", cell: (item) => fmtDateTime(item.issued_at) },
                  ]}
                />
              )}
              <Pager offset={offset} limit={PAGE_SIZE} total={summary.total} onPage={setOffset} />
              <div className={s.headActions}>
                <Link to="/statutory" className={buttonClass("secondary", { size: "sm", className: s.nowrap })}>
                  {t("payrollRun.tool.statutory")}
                </Link>
              </div>
            </Card>
          </>
        )}
      </QueryState>
    </div>
  );
}

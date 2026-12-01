// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { downloadCsv } from "../../../lib/csv-download";
import { readFailureText } from "../../../lib/refusal";
import { payrollOvertimeReceiptsQuery } from "../api";

const columns = ["id", "source_ref", "source_revision", "work_date", "from_minutes", "to_minutes",
  "pay_component", "entry_id", "evidence_kind", "evidence_id", "entitlement_won", "imported_won",
  "prior_id", "prior_won", "adjustment_won", "due_won"] as const;

export function OvertimeReceiptDownload({ run, employee }: { run: string; employee: string }) {
  const receipts = useQuery({ ...payrollOvertimeReceiptsQuery(run, employee), enabled: false, gcTime: 0, retry: false });
  const download = async () => {
    const result = await receipts.refetch();
    if (result.isSuccess) downloadCsv("overtime-settlements.csv", columns, result.data.map(r => columns.map(column => r[column] ?? "")));
  };
  return <>
    <Button size="sm" variant="secondary" disabled={receipts.isFetching} onClick={() => void download()}>{t("payrollRun.source.receipts")}</Button>
    {receipts.error && <output role="alert">{readFailureText(receipts.error)}</output>}
  </>;
}

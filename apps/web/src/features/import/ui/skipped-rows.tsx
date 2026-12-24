// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { downloadCsv } from "../../../lib/csv-download";
import { saveFile } from "../../../lib/download";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { Table } from "../../../ui/table";
import { skippedReason, skippedWorkbook, type Skipped, type Uploaded } from "../api/skipped-workbook";

/** Rows the apply held back: where each is in the file and why. They are corrected in the file and imported again. */
export function SkippedRows({ rows }: { rows: Skipped[] }) {
  if (rows.length === 0) return null;
  const title = t("import.done.skipped", { count: rows.length });
  return (
    <Card titleId="import-skipped" title={title} level={3}>
      <Table
        label={title}
        rows={rows}
        rowId={(r) => r.source_key}
        columns={[
          { header: t("importReview.col.place"), cell: (r) => t("importReview.place", { sheet: r.sheet, cell: String(r.row) }), fit: true },
          { header: t("importChanges.col.number"), cell: (r) => (r.employee_number ? <code className="code">{r.employee_number}</code> : "—"), fit: true },
          { header: t("importReview.col.reason"), cell: skippedReason },
        ]}
      />
    </Card>
  );
}

/**
 * The rows left out, to correct and upload again: in the form's layout while the page still holds the uploaded file.
 * Later only the list of them is left (the server keeps no copy of the file), as a CSV.
 */
export function SkippedDownload({ rows, uploaded }: { rows: Skipped[]; uploaded?: Uploaded }) {
  const file = useCommand({ run: () => skippedWorkbook(uploaded!, rows), forget: true, onSuccess: (blob) => saveFile(blob, "employee-import-skipped.xlsx") });
  const csv = () => downloadCsv(
    "employee-import-skipped.csv",
    ["sheet", "row", "source_key", "employee_number", "outcome", "reason_code"],
    rows.map((x) => [x.sheet, x.row, x.source_key, x.employee_number ?? "", x.outcome, x.reason_code ?? ""]),
  );
  return <>
    {uploaded && <Button disabled={file.isPending} onClick={() => file.mutate(undefined)}>{t("importReview.downloadSkipped", { count: rows.length })}</Button>}
    {(!uploaded || file.error) && <Button onClick={csv}>{t("import.downloadSkippedCsv", { count: rows.length })}</Button>}
    {file.error && <CommandError error={file.error} read />}
  </>;
}

// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { downloadCsv } from "../../../lib/csv-download";
import { CommandError } from "../../../lib/react/command-error";
import { useDownload } from "../../../lib/react/download";
import { Button } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { Table } from "../../../ui/table";
import type { ImportReport } from "../domain/contract";
import { LEFT_OUT, leftOut } from "../present";
import { skippedReason, skippedWorkbook, type Skipped, type Uploaded } from "../api/skipped-workbook";

// A filled-down column can leave thousands out: beyond these the downloaded file is the list.
const SHOWN = 100;

/** Rows the apply held back: where each is in the file and why. They are corrected in the file and imported again. */
export function SkippedRows({ rows }: { rows: Skipped[] }) {
  if (rows.length === 0) return null;
  const title = t(rows.length > SHOWN ? "importReview.leftOutFirst" : "import.done.skipped", { count: rows.length, shown: SHOWN });
  return (
    <Card titleId="import-skipped" title={title} level={3}>
      <Table
        label={title}
        rows={rows.slice(0, SHOWN)}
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
export function SkippedDownload({ rows, held = [], uploaded }: { rows: Skipped[]; held?: NonNullable<ImportReport["held_rows"]>; uploaded?: Uploaded }) {
  const file = useDownload(() => skippedWorkbook(uploaded!, rows), "employee-import-skipped.xlsx");
  // The own lines of whoever made the import are for somebody else to write: the form is not uploaded again for them, so they are in the list.
  const left = leftOut(rows, held);
  const form = uploaded !== undefined && rows.length > 0;
  return <>
    {form && <Button pending={file.isPending} onClick={file.start}>{t("importReview.downloadSkipped", { count: rows.length })}</Button>}
    {left.length > 0 && (!form || left.length > rows.length || file.error) && <Button onClick={() => downloadCsv("employee-import-skipped.csv", LEFT_OUT, left)}>{t("import.downloadSkippedCsv", { count: left.length })}</Button>}
    {file.error && <CommandError error={file.error} read />}
  </>;
}

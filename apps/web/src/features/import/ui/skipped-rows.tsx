// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Card } from "../../../ui/card/card";
import { Table } from "../../../ui/table";
import type { ImportOutcome, ImportReport } from "../domain/contract";
import { outcomeLabel, refusalLabel } from "../present";

type Skipped = NonNullable<ImportReport["skipped_rows"]>[number];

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
          { header: t("importReview.col.reason"), cell: (r) => (r.reason_code ? refusalLabel(r.reason_code) : outcomeLabel(r.outcome as ImportOutcome)) },
        ]}
      />
    </Card>
  );
}

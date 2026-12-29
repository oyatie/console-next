// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Card } from "../../../ui/card/card";
import { LongTable } from "../../../ui/long-table/long-table";
import type { ImportOutcome, ImportReport } from "../domain/contract";
import { outcomeLabel, refusalLabel } from "../present";

type Skipped = NonNullable<ImportReport["skipped_rows"]>[number];

/** Rows the apply held back: where each is in the file and why. They are corrected in the file and imported again. */
export function SkippedRows({ rows }: { rows: Skipped[] }) {
  if (rows.length === 0) return null;
  const title = t("import.done.skipped", { count: rows.length });
  return (
    <Card titleId="import-skipped" title={title} level={3} flush>
      <LongTable
        label={title}
        rows={rows}
        rowId={(r) => r.source_key}
        hasMore={false}
        onLoadMore={() => undefined}
        empty={null}
        density="compact"
        columns={[
          { id: "place", header: t("importReview.col.place"), card: "title", rowHeader: true, cell: (r) => t("importReview.place", { sheet: r.sheet, cell: String(r.row) }) },
          { id: "number", header: t("importChanges.col.number"), card: "fact", cell: (r) => (r.employee_number ? <code className="code">{r.employee_number}</code> : "—"), width: 136 },
          { id: "reason", header: t("importReview.col.reason"), card: "fact", cell: (r) => (r.reason_code ? refusalLabel(r.reason_code) : outcomeLabel(r.outcome as ImportOutcome)), width: "2fr" },
        ]}
      />
    </Card>
  );
}

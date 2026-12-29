// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { RecordPaneSection } from "../../../ui/patterns/list-record-parts";
import { Table } from "../../../ui/table";
import type { AttendancePunchBatchImportReceipt } from "../api";

type Kept = NonNullable<AttendancePunchBatchImportReceipt["declared_kept"]>[number];

/** The days a punch file left alone because someone typed hours for them, with the punches not applied. */
export function PunchImportKept({ rows }: { rows: Kept[] }) {
  if (rows.length === 0) return null;
  return (
    <RecordPaneSection title={t("attendance.punchImport.declaredKept")}>
      <Table<Kept>
        label={t("attendance.punchImport.declaredKept")}
        rows={rows}
        rowId={(row) => `${row.employee_id}-${row.work_date}`}
        columns={[
          { header: t("attendance.col.person"), card: "title", rowHeader: true, cell: (row) => [row.employee_number, row.employee_name].filter(Boolean).join(" ") },
          { header: t("attendance.col.date"), card: "fact", cell: (row) => row.work_date },
          { header: t("attendance.punchImport.keptPunches"), card: "fact", cell: (row) => row.value },
          { header: t("attendance.punchImport.errorRow"), card: "fact", cell: (row) => row.source_rows.join(", ") },
        ]}
      />
    </RecordPaneSection>
  );
}

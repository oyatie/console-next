// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { isMessageId, t } from "@console/i18n";
import { fmtZonedDateTime } from "@console/i18n/format";
import { Table } from "../../../ui/table";
import type { components } from "@console/api/schema";
import { fieldLabel } from "../present";

const label = (group: "blocker" | "work", code: string) => {
  const id = `importRollback.${group}.${code}`;
  return isMessageId(id) ? t(id) : code;
};

/** Who holds a rollback and by what: one person held keeps the whole import, so each is named, in the plan and in a refusal. */
export function RollbackBlockers({ blockers }: { blockers: components["schemas"]["EmployeeImportRollbackPreview"]["blockers"] }) {
  return <Table label={t("importRollback.blockers")} rows={blockers} rowId={(b) => [b.employee_id, b.kind, b.field, b.record, b.since].join(":")} columns={[
    { header: t("importRollback.person"), cell: (b) => <Link to="/people/$id" params={{ id: b.employee_id }} search={{}}>{[b.employee_name, b.employee_number].filter(Boolean).join(" · ") || b.employee_id}</Link> },
    { header: t("importRollback.blocker"), cell: (b) => <>{label("blocker", b.kind)}{b.field && <> · {b.kind === "work_record" ? label("work", b.field) : fieldLabel(b.field)}</>}{b.record && <> · {b.record}</>}</> },
    { header: t("importRollback.since"), cell: (b) => b.since ? fmtZonedDateTime(b.since) : t("import.rows.blank") },
  ]} />;
}

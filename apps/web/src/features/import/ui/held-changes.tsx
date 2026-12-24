// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { operationAccess } from "../../../reference/authz/domain/operation-access";
import { bulkDraft, type BulkDraft } from "../../../reference/lifecycle/api/bulk-draft";
import { Button } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { Table } from "../../../ui/table";
import type { HeldChange } from "../domain/contract";
import { appointmentLines } from "../domain/changes";
import { factText, fieldLabel, routeLabel } from "../present";

const KINDS = ["TRANSFER", "PROMOTE"] as const;

/**
 * Not applied: an import never moves a person's department, status, entity or number; each change goes to its own flow.
 * The departments and titles open a bulk appointment with those people filled in; every other one is made on the record.
 */
export function HeldChanges({ changes }: { changes: HeldChange[] }) {
  const navigate = useNavigate();
  const access = useQuery({ ...myAccessQuery, enabled: changes.length > 0 });
  if (changes.length === 0) return null;
  const title = t("import.done.held", { count: changes.length });
  const may = access.data && accessRefusal(access.data, operationAccess["POST /api/v1/employees/lifecycle-events/bulk/preview"]) === null;
  const open = (draft: BulkDraft) => {
    bulkDraft.hand(draft);
    void navigate({ to: "/people/appointments", search: { bulk: "paste" } });
  };
  return (
    <Card
      titleId="import-held"
      title={title}
      level={3}
      tools={may ? KINDS.map((kind) => {
        const { paste, count } = appointmentLines(changes, kind);
        return count > 0 && <Button key={kind} onClick={() => open({ paste, kind })}>{t(`importChanges.order.${kind}`, { n: count })}</Button>;
      }) : undefined}
    >
      <Table
        label={title}
        rows={changes}
        rowId={(h) => `${h.source_key}:${h.field}`}
        columns={[
          { header: t("import.rows.col.name"), cell: (h) => h.employee_id ? <Link to="/people/$id" params={{ id: h.employee_id }} search={{}}>{h.name}</Link> : h.name },
          { header: t("import.done.held.field"), cell: (h) => fieldLabel(h.field) },
          { header: t("import.done.held.change"), cell: (h) => `${factText(h.field, h.from)} → ${factText(h.field, h.to)}` },
          { header: t("import.done.held.route"), cell: (h) => routeLabel(h.route) },
        ]}
      />
    </Card>
  );
}

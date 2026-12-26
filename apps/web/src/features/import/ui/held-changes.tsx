// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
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
import { heldName, heldSides, routeLabel } from "../present";
import { PersonName } from "./person-name";

const KINDS = ["TRANSFER", "PROMOTE"] as const;

/**
 * Not applied: an import never moves a person's department, status, entity or number; each change goes to its own flow.
 * The departments and titles open a bulk appointment with those people filled in; every other one is made on the record.
 * The exit cells that were no exit stand apart, as they are nobody's task.
 */
export function HeldChanges({ changes }: { changes: HeldChange[] }) {
  const navigate = useNavigate();
  const tasks = changes.filter((h) => h.route !== "not_exit");
  const access = useQuery({ ...myAccessQuery, enabled: tasks.length > 0 });
  const may = access.data && accessRefusal(access.data, operationAccess["POST /api/v1/employees/lifecycle-events/bulk/preview"]) === null;
  const open = (draft: BulkDraft) => {
    bulkDraft.hand(draft);
    void navigate({ to: "/people/appointments", search: { bulk: "paste" } });
  };
  return (
    <>
      <List
        id="import-held"
        title={t("import.done.held", { count: tasks.length })}
        changes={tasks}
        tools={may ? KINDS.map((kind) => {
          const { paste, count } = appointmentLines(tasks, kind);
          return count > 0 && <Button key={kind} onClick={() => open({ paste, kind })}>{t(`importChanges.order.${kind}`, { n: count })}</Button>;
        }) : undefined}
      />
      <List id="import-held-exits" title={t("importSheet.exit.cells")} changes={changes.filter((h) => h.route === "not_exit")} />
    </>
  );
}

function List({ id, title, changes, tools }: { id: string; title: string; changes: HeldChange[]; tools?: ReactNode }) {
  if (changes.length === 0) return null;
  return (
    <Card titleId={id} title={title} level={3} tools={tools}>
      <Table
        label={title}
        rows={changes}
        rowId={(h) => `${h.source_key}:${heldName(h)}`}
        columns={[
          { header: t("import.rows.col.name"), cell: (h) => <PersonName id={h.employee_id} name={h.name} /> },
          { header: t("import.done.held.field"), cell: (h) => heldName(h) },
          { header: t("import.done.held.change"), cell: (h) => heldSides(h).join(" → ") },
          { header: t("import.done.held.route"), cell: (h) => routeLabel(h.route) },
        ]}
      />
    </Card>
  );
}

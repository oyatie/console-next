// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Card } from "../../../ui/card/card";
import { Table } from "../../../ui/table";
import type { ImportRow } from "../domain/contract";
import { heldChanges } from "../domain/changes";
import { changeText, fieldLabel, routeLabel } from "../present";

/** Not applied: an import never moves a person's department, status, entity or number; each change goes to its own flow. */
export function HeldChanges({ rows }: { rows: readonly ImportRow[] }) {
  const held = heldChanges(rows);
  if (held.length === 0) return null;
  const title = t("import.done.held", { count: held.length });
  return (
    <Card titleId="import-held" title={title} level={3}>
      <Table
        label={title}
        rows={held}
        rowId={(h) => h.key}
        columns={[
          { header: t("import.rows.col.name"), cell: (h) => h.name },
          { header: t("import.done.held.field"), cell: (h) => fieldLabel(h.change.field) },
          { header: t("import.done.held.change"), cell: (h) => (h.change.from == null && h.change.to == null ? "—" : `${changeText(h.change, "from")} → ${changeText(h.change, "to")}`) },
          { header: t("import.done.held.route"), cell: (h) => routeLabel(h.change.route) },
        ]}
      />
    </Card>
  );
}

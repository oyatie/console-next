// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Card } from "../../../ui/card/card";
import { Table } from "../../../ui/table";
import type { ImportRow } from "../domain/contract";
import { heldChanges } from "../domain/changes";
import { heldName, heldSides, routeLabel } from "../present";
import { PersonName } from "./person-name";

/**
 * Not applied: an import never moves a person's department, status, entity or number; each change goes to its own flow.
 * The exit cells that were no exit stand apart, as they are nobody's task.
 */
export function HeldChanges({ rows }: { rows: readonly ImportRow[] }) {
  const held = heldChanges(rows);
  const tasks = held.filter((h) => h.change.route !== "not_exit");
  return (
    <>
      <List id="import-held" title={t("import.done.held", { count: tasks.length })} held={tasks} />
      <List id="import-held-exits" title={t("importSheet.exit.cells")} held={held.filter((h) => h.change.route === "not_exit")} />
    </>
  );
}

function List({ id, title, held }: { id: string; title: string; held: ReturnType<typeof heldChanges> }) {
  if (held.length === 0) return null;
  return (
    <Card titleId={id} title={title} level={3}>
      <Table
        label={title}
        rows={held}
        rowId={(h) => h.key}
        columns={[
          { header: t("import.rows.col.name"), cell: (h) => <PersonName id={h.person} name={h.name} /> },
          { header: t("import.done.held.field"), cell: (h) => heldName(h.change) },
          { header: t("import.done.held.change"), cell: (h) => heldSides(h.change).join(" → ") },
          { header: t("import.done.held.route"), cell: (h) => routeLabel(h.change.route) },
        ]}
      />
    </Card>
  );
}

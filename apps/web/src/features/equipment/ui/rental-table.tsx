// SPDX-License-Identifier: LicenseRef-Proprietary
import { codeLabel } from "../present";
import { t } from "@console/i18n";
import { LongTable } from "../../../ui/long-table/long-table";
import { EmptyState } from "../../../ui/empty-state";

export function RentalTable<T>({
  label,
  rows,
  id,
  name,
  state,
  reference,
  selected,
  open,
}: {
  label: string;
  rows: T[];
  id: (row: T) => string;
  name: (row: T) => string;
  state: (row: T) => string;
  reference: (row: T) => string;
  selected?: string;
  open: (id: string) => void;
}) {
  return (
    <LongTable
      label={label}
      rows={rows}
      rowId={id}
      total={rows.length}
      hasMore={false}
      onLoadMore={() => {}}
      onRowAction={open}
      activeRowId={selected}
      empty={<EmptyState title={t("equipment.empty")} reason={null} />}
      columns={[
        { id: "name", header: t("equipment.name"), rowHeader: true, card: "title", cell: name },
        { id: "status", header: t("equipment.status"), card: "status", cell: (row) => codeLabel(state(row)) },
        { id: "reference", header: t("equipment.reference"), card: "fact", cell: reference },
      ]}
    />
  );
}

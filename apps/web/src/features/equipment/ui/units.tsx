// SPDX-License-Identifier: LicenseRef-Proprietary
import { codeLabel } from "../present";
import { valueOf } from "../domain/fields";
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDateTime, fmtKrw } from "@console/i18n/format";
import { Pager } from "../../../ui/pager";
import { Field, TextInput } from "../../../ui/field/field";
import { branchesQuery } from "../../../reference/org/api";
import { Button } from "../../../ui/button/button";
import { ListRecord } from "../../../ui/patterns/list-record";
import { QueryState } from "../../../lib/react/query-state";
import { KeyValue } from "../../../ui/key-value/key-value";
import { Receipt } from "../../../ui/receipt/receipt";
import { historyQuery, pageSize, registerUnit, unitQuery, unitsQuery } from "../api/rentals";
import { EquipmentCommand } from "./command-sheet";
import { RentalTable } from "./rental-table";
import { useEquipmentPermissions } from "./use-permissions";

function UnitRecord({ id }: { id: string }) {
  const detail = useQuery(unitQuery(id));
  const [offset, page] = useState(0);
  const history = useQuery(historyQuery(id, offset));
  return (
    <>
      <QueryState q={detail}>
        {() =>
          detail.data && (
            <>
              <KeyValue
                items={[
                  { key: "capacity", label: t("equipment.field.capacityClass"), value: detail.data.capacityClass },
                  {
                    key: "cost",
                    label: t("equipment.field.acquisitionCostMinor"),
                    value: fmtKrw(String(detail.data.acquisitionCostMinor)),
                  },
                ]}
              />
              {detail.data.activeCaseId && (
                <Link to="/equipment-3r/rental-cases/$caseId" params={{ caseId: detail.data.activeCaseId }}>
                  {t("equipment.openRental")}
                </Link>
              )}
            </>
          )
        }
      </QueryState>
      <QueryState q={history}>
        {() => (
          <>
            <ol>
              {history.data?.slice(0, pageSize).map((event, i) => (
                <li key={event.aggregateId + event.occurredAt + i}>
                  {fmtDateTime(event.occurredAt)} · {codeLabel(event.transition)}
                </li>
              ))}
            </ol>
            <Pager offset={offset} limit={pageSize} more={(history.data?.length ?? 0) > pageSize} onPage={page} />
          </>
        )}
      </QueryState>
    </>
  );
}

export function RentalUnits() {
  const [offset, page] = useState(0);
  const [filter, search] = useState("");
  const query = useQuery(unitsQuery(offset, filter));
  const [selected, select] = useState<string>();
  const [creating, create] = useState(false);
  const [receipt, saved] = useState("");
  const { can } = useEquipmentPermissions();
  const branches = useQuery({ ...branchesQuery, enabled: creating });
  const rows = query.data?.slice(0, pageSize) ?? [];
  const row = rows.find((r) => r.id === selected);
  return (
    <ListRecord
      q={query}
      head={{
        title: t("equipment.units"),
        actions: can("equipment_3r_registry") && (
          <Button onClick={() => create(true)}>{t("equipment.registerUnit")}</Button>
        ),
      }}
      notes={receipt && <Receipt state="recorded" message={receipt} />}
      filters={
        <Field label={t("equipment.search")} required={false}>
          {(p) => (
            <TextInput
              {...p}
              type="search"
              maxLength={160}
              value={filter}
              onChange={(e) => {
                search(e.target.value);
                page(0);
                select(undefined);
              }}
            />
          )}
        </Field>
      }
      foot={
        <Pager
          offset={offset}
          limit={pageSize}
          more={(query.data?.length ?? 0) > pageSize}
          onPage={(n) => {
            page(n);
            select(undefined);
          }}
        />
      }
      list={
        <RentalTable
          label={t("equipment.units")}
          rows={rows}
          id={(r) => r.id}
          name={(r) => r.serialNo}
          state={(r) => r.availability}
          reference={(r) => r.modelName}
          selected={selected}
          open={select}
        />
      }
      record={
        row && {
          id: row.id,
          title: row.serialNo,
          label: t("equipment.asset"),
          onClose: () => select(undefined),
          children: <UnitRecord key={row.id} id={row.id} />,
        }
      }
      overlays={
        creating && (
          <QueryState q={branches}>
            {() => (
              <EquipmentCommand
                title={t("equipment.registerUnit")}
                subject={t("equipment.units")}
                action={{ kind: "equipmentRecord", mode: "record" }}
                close={() => create(false)}
                fields={[
                  {
                    key: "branchId",
                    kind: "select",
                    options: (branches.data ?? [])
                      .filter((b) => can("equipment_3r_registry", b.id))
                      .map((b) => ({ value: b.id, label: b.name })),
                  },
                  { key: "serialNo", length: 80 },
                  { key: "modelName", length: 120 },
                  { key: "capacityClass", length: 40 },
                  { key: "acquisitionCostMinor", kind: "number", min: 0 },
                ]}
                run={(v, key) =>
                  registerUnit(
                    {
                      branchId: valueOf(v, "branchId"),
                      serialNo: valueOf(v, "serialNo"),
                      modelName: valueOf(v, "modelName"),
                      capacityClass: valueOf(v, "capacityClass"),
                      acquisitionCostMinor: Number(v.acquisitionCostMinor),
                    },
                    key,
                  )
                }
                done={(unit) => {
                  create(false);
                  search("");
                  page(0);
                  select(unit.id);
                  saved(t("equipment.recorded", { name: unit.serialNo }));
                }}
              />
            )}
          </QueryState>
        )
      }
    />
  );
}

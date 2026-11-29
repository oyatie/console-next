// SPDX-License-Identifier: LicenseRef-Proprietary
import { valueOf } from "../domain/fields";
import { useState } from "react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtKrw } from "@console/i18n/format";
import { Pager } from "../../../ui/pager";
import { Field, TextInput } from "../../../ui/field/field";
import { Button } from "../../../ui/button/button";
import { KeyValue } from "../../../ui/key-value/key-value";
import { ListRecord } from "../../../ui/patterns/list-record";
import { QueryState } from "../../../lib/react/query-state";
import { casesQuery, pageSize, quoteRental, unitsQuery } from "../api/rentals";
import { EquipmentCommand } from "./command-sheet";
import { RentalTable } from "./rental-table";
import { useEquipmentPermissions } from "./use-permissions";

export function RentalCases() {
  const [offset, page] = useState(0);
  const [filter, search] = useState("");
  const [unitSearch, findUnit] = useState("");
  const [unitOffset, unitPage] = useState(0);
  const query = useQuery(casesQuery(offset, filter));
  const [selected, select] = useState<string>();
  const [creating, create] = useState(false);
  const navigate = useNavigate();
  const { can } = useEquipmentPermissions();
  const units = useQuery({
    ...unitsQuery(unitOffset, unitSearch),
    placeholderData: keepPreviousData,
    enabled: creating,
  });
  const rows = query.data?.slice(0, pageSize) ?? [];
  const row = rows.find((r) => r.id === selected);
  const options = (units.data?.slice(0, pageSize) ?? []).filter(
    (u) => u.availability !== "SOLD" && can("equipment_3r_quote", u.branchId),
  );
  return (
    <ListRecord
      q={query}
      head={{
        title: t("equipment.cases"),
        actions: can("equipment_3r_quote") && <Button onClick={() => create(true)}>{t("equipment.openQuote")}</Button>,
      }}
      filters={
        <Field label={t("equipment.searchCases")} required={false}>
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
          label={t("equipment.cases")}
          rows={rows}
          id={(r) => r.id}
          name={(r) => r.customerName}
          state={(r) => r.status}
          reference={(r) => r.siteReference}
          selected={selected}
          open={select}
        />
      }
      record={
        row && {
          id: row.id,
          title: row.customerName,
          label: t("equipment.rental"),
          onClose: () => select(undefined),
          expand: (
            <Link to="/equipment-3r/rental-cases/$caseId" params={{ caseId: row.id }}>
              {t("equipment.openRental")}
            </Link>
          ),
          children: (
            <KeyValue
              items={[
                { key: "site", label: t("equipment.field.siteReference"), value: row.siteReference },
                {
                  key: "rate",
                  label: t("equipment.field.monthlyRateMinor"),
                  value: fmtKrw(String(row.monthlyRateMinor)),
                },
                { key: "term", label: t("equipment.field.durationMonths"), value: String(row.durationMonths) },
              ]}
            />
          ),
        }
      }
      overlays={
        creating && (
          <QueryState q={units}>
            {() => (
              <EquipmentCommand
                title={t("equipment.openQuote")}
                subject={t("equipment.cases")}
                close={() => create(false)}
                action={{ kind: "rentalCase", mode: "record" }}
                before={
                  <>
                    <Field label={t("equipment.searchUnit")} required={false}>
                      {(p) => (
                        <TextInput
                          {...p}
                          type="search"
                          maxLength={160}
                          value={unitSearch}
                          onChange={(e) => {
                            findUnit(e.target.value);
                            unitPage(0);
                          }}
                        />
                      )}
                    </Field>
                    <Pager
                      offset={unitOffset}
                      limit={pageSize}
                      more={(units.data?.length ?? 0) > pageSize}
                      onPage={unitPage}
                    />
                  </>
                }
                fields={[
                  {
                    key: "unitId",
                    kind: "select",
                    options: options.map((u) => ({ value: u.id, label: u.serialNo + " · " + u.modelName })),
                  },
                  { key: "customerName", length: 160 },
                  { key: "siteReference", length: 200 },
                  { key: "monthlyRateMinor", kind: "number", min: 1 },
                  { key: "durationMonths", kind: "number", min: 1, max: 120 },
                ]}
                run={(v, key) =>
                  quoteRental(
                    {
                      branchId: options.find((u) => u.id === valueOf(v, "unitId"))!.branchId,
                      unitId: valueOf(v, "unitId"),
                      customerName: valueOf(v, "customerName"),
                      siteReference: valueOf(v, "siteReference"),
                      monthlyRateMinor: Number(v.monthlyRateMinor),
                      durationMonths: Number(v.durationMonths),
                      currencyCode: "KRW",
                    },
                    key,
                  )
                }
                done={(r) => {
                  create(false);
                  void navigate({ to: "/equipment-3r/rental-cases/$caseId", params: { caseId: r.id } });
                }}
              />
            )}
          </QueryState>
        )
      }
    />
  );
}

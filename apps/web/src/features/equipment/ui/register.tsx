// SPDX-License-Identifier: LicenseRef-Proprietary
import { Toolbar } from "../../../ui/toolbar/toolbar";
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { Field, TextInput } from "../../../ui/field/field";
import { KeyValue } from "../../../ui/key-value/key-value";
import { ListRecord } from "../../../ui/patterns/list-record";
import { Pager } from "../../../ui/pager";
import { QueryState } from "../../../lib/react/query-state";
import { assetsQuery, createAsset, lookupQuery, suggestQuery } from "../api/registry";
import { EquipmentCommand } from "./command-sheet";
import { RentalTable } from "./rental-table";
import { createInput, profileFields } from "./profile-fields";
import { useEquipmentPermissions } from "./use-permissions";

export function EquipmentRegister() {
  const [filter, search] = useState("");
  const [offset, page] = useState(0);
  const [selected, select] = useState<string>();
  const [creating, create] = useState(false);
  const [showLookup, lookup] = useState(false);
  const navigate = useNavigate();
  const { can } = useEquipmentPermissions();
  const query = useQuery(assetsQuery(filter, offset));
  const rows = query.data?.items ?? [];
  const row = rows.find((r) => r.equipment_id === selected);
  return (
    <ListRecord
      q={query}
      head={{
        title: t("equipment.register"),
        actions: (
          <Toolbar>
            <Button onClick={() => lookup(!showLookup)} aria-expanded={showLookup}>
              {t("equipment.lookup")}
            </Button>
            {(can("equipment_register_edit") || can("equipment_manage")) && (
              <Button onClick={() => create(true)}>{t("equipment.new")}</Button>
            )}
          </Toolbar>
        ),
      }}
      filters={
        <Field label={t("equipment.search")} required={false}>
          {(p) => (
            <TextInput
              {...p}
              type="search"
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
      notes={showLookup && <Lookup />}
      list={
        <RentalTable
          label={t("equipment.register")}
          rows={rows}
          id={(r) => r.equipment_id}
          name={(r) => r.equipment_no}
          state={(r) => r.status}
          reference={(r) => r.site_name}
          selected={selected}
          open={select}
        />
      }
      foot={
        query.data && (
          <Pager
            offset={offset}
            total={query.data.total}
            limit={25}
            onPage={(n) => {
              page(n);
              select(undefined);
            }}
          />
        )
      }
      record={
        row && {
          id: row.equipment_id,
          label: t("equipment.asset"),
          title: row.equipment_no,
          onClose: () => select(undefined),
          expand: (
            <Link to={"/equipment/$id" as never} params={{ id: row.equipment_id } as never}>
              {t("equipment.openAsset")}
            </Link>
          ),
          children: (
            <KeyValue
              items={[
                { key: "customer", label: t("equipment.field.customer_name"), value: row.customer_name },
                { key: "model", label: t("equipment.field.model"), value: row.model ?? "—" },
              ]}
            />
          ),
        }
      }
      overlays={
        creating && (
          <EquipmentCommand
            title={t("equipment.new")}
            subject={t("equipment.register")}
            action={{ kind: "equipmentRecord", mode: "record" }}
            fields={profileFields(true)}
            close={() => create(false)}
            run={(v, k) => createAsset(createInput(v), k)}
            done={(out) => {
              create(false);
              void navigate({ to: "/equipment/$id" as never, params: { id: out.id } as never });
            }}
          />
        )
      }
    />
  );
}
function Lookup() {
  const [term, set] = useState("");
  const [exact, setExact] = useState("");
  const matches = useQuery({ ...suggestQuery(term), enabled: !!term.trim() });
  const row = useQuery({ ...lookupQuery(exact), enabled: !!exact });
  return (
    <>
      <Field label={t("equipment.field.management_no")} required={false}>
        {(p) => (
          <TextInput
            {...p}
            value={term}
            onChange={(e) => {
              set(e.target.value);
              setExact("");
            }}
          />
        )}
      </Field>
      <Button disabled={!term.trim()} onClick={() => setExact(term.trim())}>
        {t("equipment.lookup")}
      </Button>
      {exact ? (
        <QueryState q={row}>
          {(r) => (
            <Link to={"/equipment/$id" as never} params={{ id: r.id } as never}>
              {r.equipment_no} · {r.site.name}
            </Link>
          )}
        </QueryState>
      ) : (
        term.trim() && (
          <QueryState q={matches}>
            {(r) => (
              <ul>
                {r.items.map((m) => (
                  <li key={m.id}>
                    <Link to={"/equipment/$id" as never} params={{ id: m.id } as never}>
                      {m.management_no} · {m.equipment_no}
                    </Link>
                  </li>
                ))}
              </ul>
            )}
          </QueryState>
        )
      )}
    </>
  );
}

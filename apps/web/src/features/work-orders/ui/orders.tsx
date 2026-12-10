// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { Worklist } from "../../../ui/patterns/worklist";
import { Field } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { Pager } from "../../../ui/pager";
import { LongTable } from "../../../ui/long-table/long-table";
import { EmptyState } from "../../../ui/empty-state";
import { ordersQuery, pageSize, type S } from "../api/queries";
import { code } from "../present";
import { statuses } from "../domain/forms";
import { useWorkAccess } from "./use-work-access";
import { ActionForm } from "./action-form";
export function WorkOrders() {
  const [status, filter] = useState<S["WorkOrderStatus"]>();
  const [mine, mineOnly] = useState(false);
  const [offset, page] = useState(0);
  const [open, create] = useState(false);
  const query = useQuery(ordersQuery(offset, mine, status));
  const { can } = useWorkAccess();
  const nav = useNavigate();
  const rows = query.data?.items ?? [];
  return (
    <Worklist
      q={query}
      head={{
        title: t("workOps.orders"),
        primary: can("work_order_create")
          ? { id: "create", label: t("workOps.create"), onAction: () => create(true) }
          : undefined,
      }}
      filters={
        <>
          <Field label={t("workOps.mechanic")} required={false}>
            {(p) => (
              <SelectInput
                {...p}
                value={mine ? "me" : "all"}
                onChange={(e) => {
                  page(0);
                  mineOnly(e.target.value === "me");
                }}
              >
                <option value="all">{t("workOps.all")}</option>
                <option value="me">{t("workOps.mine")}</option>
              </SelectInput>
            )}
          </Field>
          <Field label={t("workOps.status")} required={false}>
            {(p) => (
              <SelectInput
                {...p}
                value={status ?? ""}
                onChange={(e) => {
                  page(0);
                  filter(statuses.find((x) => x === e.target.value));
                }}
              >
                <option value="">{t("workOps.all")}</option>
                {statuses.map((s) => (
                  <option key={s} value={s}>
                    {code(s)}
                  </option>
                ))}
              </SelectInput>
            )}
          </Field>
        </>
      }
      list={
        <LongTable
          label={t("workOps.orders")}
          rows={rows}
          rowId={(r) => r.id}
          total={rows.length}
          hasMore={false}
          onLoadMore={() => {}}
          onRowAction={(id) => void nav({ to: "/work-orders/$workOrderId" as never, params: { workOrderId: id } as never })}
          empty={<EmptyState title={t("workOps.empty")} reason={null} />}
          columns={[
            { id: "order", header: t("workOps.order"), rowHeader: true, card: "title", cell: (r) => <Link to={"/work-orders/$workOrderId" as never} params={{ workOrderId: r.id } as never}>{r.request_no}</Link> },
            { id: "asset", header: t("workOps.asset"), card: "fact", cell: (r) => r.equipment.equipment_no },
            { id: "site", header: t("workOps.site"), card: "fact", cell: (r) => r.site.name },
            { id: "priority", header: t("workOps.priority"), card: "fact", cell: (r) => code(r.priority) },
            { id: "status", header: t("workOps.status"), card: "status", cell: (r) => code(r.status) },
          ]}
        />
      }
      foot={<Pager offset={offset} total={query.data?.total ?? 0} limit={pageSize} onPage={page} />}
      overlays={
        open && (
          <ActionForm
            kind="create"
            close={() => create(false)}
            done={(r) => {
              create(false);
              if (r.id) void nav({ to: "/work-orders/$workOrderId" as never, params: { workOrderId: r.id } as never });
            }}
          />
        )
      }
    />
  );
}

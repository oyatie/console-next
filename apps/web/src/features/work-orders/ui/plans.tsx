// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { ListRecord } from "../../../ui/patterns/list-record";
import { Field } from "../../../ui/field/field";
import { DateInput } from "../../../ui/date/date-input";
import { Button } from "../../../ui/button/button";
import { Pager } from "../../../ui/pager";
import { Receipt } from "../../../ui/receipt/receipt";
import { QueryState } from "../../../lib/react/query-state";
import { EmptyState } from "../../../ui/empty-state";
import { plansQuery, planQuery, pageSize, type Plan } from "../api/queries";
import { code } from "../present";
import type { PlanAction } from "../domain/forms";
import { useWorkAccess } from "./use-work-access";
import { ActionForm } from "./action-form";
export function WorkPlans() {
  const [date, filter] = useState("");
  const [offset, page] = useState(0);
  const [id, select] = useState("");
  const [action, edit] = useState<PlanAction>();
  const [saved, receipt] = useState(false);
  const q = useQuery(plansQuery(offset, date));
  const detail = useQuery({ ...planQuery(id), enabled: !!id });
  const access = useWorkAccess();
  const rows = q.data?.items ?? [];
  const row = detail.isSuccess && !detail.isPlaceholderData ? detail.data : undefined;
  return (
    <ListRecord
      q={q}
      head={{
        title: t("workOps.plans"),
        actions: access.can("daily_plan_request") && (
          <Button onClick={() => edit("newPlan")}>{t("workOps.newPlan")}</Button>
        ),
      }}
      notes={saved && <Receipt state="recorded" message={t("workOps.saved")} />}
      filters={
        <Field label={t("workOps.planDate")} required={false}>
          {(p) => (
            <DateInput
              {...p}
              label={t("workOps.planDate")}
              value={date}
              onChange={(value, entered) => {
                if (!entered) return;
                filter(value);
                select("");
                page(0);
              }}
            />
          )}
        </Field>
      }
      list={
        rows.length ? (
          <ul>
            {rows.slice(0, pageSize).map((p) => (
              <li key={p.id}>
                <Button aria-pressed={p.id === id} onClick={() => select(p.id ?? "")}>
                  {p.plan_date} · {p.mechanic_name ?? p.mechanic_id} · {code(p.status)}
                </Button>
              </li>
            ))}
          </ul>
        ) : (
          <EmptyState reason={null} title={t("workOps.empty")} />
        )
      }
      foot={
        <Pager
          offset={offset}
          limit={pageSize}
          more={rows.length > pageSize}
          onPage={(n) => {
            page(n);
            select("");
          }}
        />
      }
      record={
        id
          ? {
              id,
              label: t("workOps.plan"),
              title: row?.plan_date ?? t("workOps.plan"),
              onClose: () => select(""),
              children: <QueryState q={detail}>{(r) => <PlanBody row={r} edit={edit} />}</QueryState>,
            }
          : undefined
      }
      overlays={
        action &&
        (action === "newPlan" || row) && (
          <ActionForm
            kind={action}
            plan={action === "newPlan" ? undefined : row}
            close={() => edit(undefined)}
            done={(r) => {
              edit(undefined);
              receipt(true);
              if (r.id) select(r.id);
            }}
          />
        )
      }
    />
  );
}
function PlanBody({ row, edit }: { row: Plan; edit: (a: PlanAction) => void }) {
  const auth = useWorkAccess();
  const request = auth.can("daily_plan_request", row.branch_id) && auth.user === row.mechanic_id;
  const action =
    row.status === "DRAFT" && request
      ? "sendPlan"
      : row.status === "REQUESTED" && auth.can("daily_plan_review", row.branch_id)
        ? "reviewPlan"
        : row.status === "APPROVED" && request
          ? "confirmPlan"
          : undefined;
  return (
    <>
      <p>
        {row.mechanic_name ?? row.mechanic_id} · {code(row.status)}
      </p>
      <ol>
        {row.items?.map((x) => (
          <li key={x.sort_order}>
            {[x.request_no, x.equipment_no, x.customer_name, x.site_name, x.description].filter(Boolean).join(" · ")}
          </li>
        ))}
      </ol>
      {action && <Button onClick={() => edit(action)}>{t(`workOps.${action}`)}</Button>}
    </>
  );
}

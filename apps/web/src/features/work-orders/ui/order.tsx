// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { Segmented } from "../../../ui/button/segmented";
import { ActionBar } from "../../../ui/action-bar/action-bar";
import { Pager } from "../../../ui/pager";
import { Button } from "../../../ui/button/button";
import { KeyValue } from "../../../ui/key-value/key-value";
import { RecordPattern } from "../../../ui/patterns/record";
import { Receipt } from "../../../ui/receipt/receipt";
import { QueryState } from "../../../lib/react/query-state";
import { orderQuery, relatedQuery, summaryQuery, type Order } from "../api/queries";
import { code } from "../present";
import type { OrderAction } from "../domain/forms";
import { orderActions } from "../domain/actions";
import { useWorkAccess } from "./use-work-access";
import { ActionForm } from "./action-form";
import { Flow, Costs } from "./order-related";
const route = getRouteApi("/app/work-orders/$workOrderId" as never);
export function WorkOrderRecord() {
  const { workOrderId } = route.useParams() as { workOrderId: string };
  return <RecordView key={workOrderId} id={workOrderId} />;
}
function RecordView({ id }: { id: string }) {
  const query = useQuery(orderQuery(id));
  const row = query.data;
  const [tab, show] = useState<"summary" | "relations" | "history" | "workflow">("summary");
  const [action, edit] = useState<OrderAction>();
  const [receipt, saved] = useState(false);
  const access = useWorkAccess();
  const [offset, page] = useState(0);
  const related = useQuery({ ...relatedQuery(id, offset), enabled: tab === "relations" && !!row });
  const summary = useQuery({ ...summaryQuery(id), enabled: tab === "history" && !!row });
  const actions = row
    ? orderActions(row, access, tab === "relations", !!related.data?.targets.some((x) => x.status === "REQUESTED"))
    : [];
  return (
    <RecordPattern
      q={query}
      head={{ title: t("workOps.order"), recordTitle: row?.request_no }}
      notes={receipt && <Receipt state="recorded" message={t("workOps.saved")} />}
      sections={
        row && (
          <>
            <Segmented
              label={t("workOps.order")}
              items={(["summary", "relations", "history", "workflow"] as const).map((k) => ({
                id: k,
                label: t(`workOps.${k}`),
              }))}
              value={tab}
              onChange={show}
            />
            {(tab === "summary" || tab === "relations") && actions.length > 0 && (
              <ActionBar
                actions={actions.map((k) => (
                  <Button key={k} onClick={() => edit(k)}>
                    {t(`workOps.${k}`)}
                  </Button>
                ))}
              />
            )}
            {tab === "summary" && <Overview row={row} />}
            {tab === "relations" && (
              <>
                <QueryState q={related}>
                  {(r) => (
                    <>
                      <h2>{t("workOps.targets")}</h2>
                      {!r.targets.length && <p>{t("workOps.empty")}</p>}
                      <ol>
                        {r.targets.slice(0, 25).map((x) => (
                          <li key={x.id}>
                            {fmtDateTime(x.due_at)} · {x.reason} · {code(x.status)} {x.review_memo}
                          </li>
                        ))}
                      </ol>
                      <h2>{t("workOps.outsourcing")}</h2>
                      {!r.outsourcing.length && <p>{t("workOps.empty")}</p>}
                      <ul>
                        {r.outsourcing.slice(0, 25).map((x) => (
                          <li key={x.id}>
                            {x.vendor} · {x.reason} · {code(x.status)}
                          </li>
                        ))}
                      </ul>
                      <Pager
                        offset={offset}
                        limit={25}
                        more={r.targets.length > 25 || r.outsourcing.length > 25}
                        onPage={page}
                      />
                    </>
                  )}
                </QueryState>
                <Costs row={row} />
              </>
            )}
            {tab === "history" && (
              <>
                <h2>{t("workOps.evidence")}</h2>
                <QueryState q={summary}>
                  {(s) => <p>{t(s.evidence_verified ? "workOps.verified" : "workOps.pending")}</p>}
                </QueryState>
                <ul>
                  {row.evidence.map((x) => (
                    <li key={x.id}>
                      {code(x.stage)} · {x.content_type} · {code(x.worm_replica_status)} · {fmtDateTime(x.created_at)}
                    </li>
                  ))}
                </ul>
                <h2>{t("workOps.history")}</h2>
                <ol>
                  {row.status_history.map((x) => (
                    <li key={x.id}>
                      {fmtDateTime(x.occurred_at)} · {code(x.to_status)}
                    </li>
                  ))}
                </ol>
              </>
            )}
            {tab === "workflow" && <Flow id={id} />}
          </>
        )
      }
      overlays={
        action &&
        row && (
          <ActionForm
            kind={action}
            order={row}
            targets={related.data?.targets.slice(0, 25)}
            close={() => edit(undefined)}
            done={() => {
              edit(undefined);
              saved(true);
            }}
          />
        )
      }
    />
  );
}
function Overview({ row }: { row: Order }) {
  const items = {
    status: code(row.status),
    priority: code(row.priority),
    asset: row.equipment.equipment_no,
    site: row.site.name,
    customer: row.customer.name,
    symptom: row.symptom,
    request: row.customer_request,
    classification: code(row.maintenance_type),
    cause: code(row.maintenance_cause),
    result: code(row.result_type),
    diagnosis: row.diagnosis,
    actionTaken: row.action_taken,
    due: row.target_due_at && fmtDateTime(row.target_due_at),
    updated: fmtDateTime(row.updated_at),
    mechanic: row.assignments.map((x) => [x.mechanic_name, code(x.role)].join(" · ")).join(", "),
  };
  return (
    <>
      <KeyValue
        items={Object.entries(items).map(([k, v]) => ({
          key: k,
          label: t(`workOps.${k as keyof typeof items}`),
          value: v || "—",
        }))}
      />
      <h2>{t("workOps.approvals")}</h2>
      <ol>
        {row.approval_line.map((x) => (
          <li key={x.id}>
            {code(x.role)} · {x.approver_name ?? "—"} · {code(x.status)} {x.decision_comment}
          </li>
        ))}
      </ol>
    </>
  );
}

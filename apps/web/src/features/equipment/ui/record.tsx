// SPDX-License-Identifier: LicenseRef-Proprietary
import { Toolbar } from "../../../ui/toolbar/toolbar";
import { codeLabel } from "../present";
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi, useNavigate } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { Button } from "../../../ui/button/button";
import { KeyValue } from "../../../ui/key-value/key-value";
import { RecordPattern } from "../../../ui/patterns/record";
import { Receipt } from "../../../ui/receipt/receipt";
import { QueryState } from "../../../lib/react/query-state";
import { assetQuery, timelineQuery, versionsQuery, transfersQuery } from "../api/registry";
import { useEquipmentPermissions } from "./use-permissions";
import { RecordCommand, type RecordAction } from "./record-commands";
import { Costs } from "./costs";
const route = getRouteApi("/app/equipment/$id" as never);
export function EquipmentRecord() {
  const { id } = route.useParams() as { id: string };
  return <RecordView key={id} id={id} />;
}
function RecordView({ id }: { id: string }) {
  const query = useQuery(assetQuery(id));
  const row = query.data;
  const [tab, show] = useState<"profile" | "history" | "ownership" | "financial">("profile");
  const [action, edit] = useState<RecordAction>();
  const [receipt, saved] = useState("");
  const navigate = useNavigate();
  const { can } = useEquipmentPermissions();
  const manage = !!row && (can("equipment_register_edit", row.branch_id) || can("equipment_manage", row.branch_id));
  const financial =
    !!row &&
    ["equipment_cost_ledger_read", "equipment_cost_ledger_write", "rental_quote_manage"].some((k) =>
      can(k, row.branch_id),
    );
  const timeline = useQuery({ ...timelineQuery(id), enabled: tab === "history" });
  const versions = useQuery({ ...versionsQuery(id), enabled: tab === "history" });
  const transfers = useQuery({ ...transfersQuery(id), enabled: manage && tab === "ownership" });
  const button = (a: RecordAction) => (
    <Button key={a} onClick={() => edit(a)}>
      {t(`equipment.command.${a}`)}
    </Button>
  );
  return (
    <RecordPattern
      q={query}
      head={{ title: t("equipment.asset"), recordTitle: row?.equipment_no }}
      notes={receipt && <Receipt state="recorded" message={receipt} />}
      sections={
        row && (
          <>
            <Toolbar>
              {(
                [
                  "profile",
                  "history",
                  ...(manage ? ["ownership" as const] : []),
                  ...(financial ? ["financial" as const] : []),
                ] as const
              ).map((v) => (
                <Button key={v} aria-pressed={tab === v} onClick={() => show(v)}>
                  {t(`equipment.tab.${v}`)}
                </Button>
              ))}
            </Toolbar>
            {tab === "profile" && (
              <>
                <KeyValue
                  items={[
                    { key: "status", label: t("equipment.status"), value: codeLabel(row.status) },
                    ...(
                      [
                        "customer_name",
                        "site_name",
                        "model",
                        "maker",
                        "vin",
                        "specification",
                        "ton_text",
                        "management_no",
                        "asset_owner",
                      ] as const
                    ).map((key) => ({ key, label: t(`equipment.field.${key}`), value: row[key] ?? "—" })),
                    {
                      key: "update",
                      label: t("equipment.updated"),
                      value: fmtDateTime(row.revision ?? row.updated_at),
                    },
                  ]}
                />
                {manage && (
                  <Toolbar>
                    {(["edit", "action", "assign", "release", "delete"] as const).map(button)}
                  </Toolbar>
                )}
              </>
            )}
            {tab === "history" && (
              <>
                <QueryState q={timeline}>
                  {(s) => (
                    <>
                      <ol>
                        {s.lifecycle_events.map((e) => (
                          <li key={e.id}>
                            {e.occurred_at ? fmtDateTime(e.occurred_at) : e.event_date} · {e.label} {e.description}
                          </li>
                        ))}
                      </ol>
                      <ul>
                        {s.graph.edges.map((e, i) => (
                          <li key={i}>
                            {s.graph.nodes.find((n) => n.id === e.from)?.label} · {e.label} ·{" "}
                            {s.graph.nodes.find((n) => n.id === e.to)?.label}
                          </li>
                        ))}
                      </ul>
                    </>
                  )}
                </QueryState>
                <QueryState q={versions}>
                  {(v) => (
                    <>
                      <ol>
                        {v.items.map((x) => (
                          <li key={x.version}>
                            {x.version} · {fmtDateTime(x.createdAt)} · {codeLabel(x.status)}
                          </li>
                        ))}
                      </ol>
                      {manage && v.items.length > 1 && button("rollback")}
                    </>
                  )}
                </QueryState>
              </>
            )}
            {manage && tab === "ownership" && (
              <QueryState q={transfers}>
                {(r) => (
                  <>
                    {button("transfer")}
                    {r.items.some((x) => x.status === "PENDING") && button("decide")}
                    <ol>
                      {r.items.map((x) => (
                        <li key={x.id}>
                          {[x.from_owner, x.to_owner].join(" → ")} · {x.reason} · {codeLabel(x.status)}
                          <ul>
                            {x.approval_line.map((s) => (
                              <li key={s.step_key}>
                                {s.label} · {codeLabel(s.status)} {s.comment}
                              </li>
                            ))}
                          </ul>
                        </li>
                      ))}
                    </ol>
                  </>
                )}
              </QueryState>
            )}
            {financial && tab === "financial" && <Costs row={row} />}
          </>
        )
      }
      overlays={
        manage &&
        row &&
        action && (
          <RecordCommand
            command={action}
            row={row}
            close={() => edit(undefined)}
            done={() => {
              saved(t("equipment.recorded", { name: t(`equipment.command.${action}`) }));
              edit(undefined);
              if (action === "delete") void navigate({ to: "/equipment" as never });
            }}
          />
        )
      }
    />
  );
}

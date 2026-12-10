// SPDX-License-Identifier: LicenseRef-Proprietary
import { Toolbar } from "../../../ui/toolbar/toolbar";
import { codeLabel } from "../present";
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtKrw, fmtDateTime } from "@console/i18n/format";
import { Button } from "../../../ui/button/button";
import { DocumentDecision } from "../../../ui/patterns/document-decision";
import { Receipt } from "../../../ui/receipt/receipt";
import { KeyValue } from "../../../ui/key-value/key-value";
import { QueryState } from "../../../lib/react/query-state";
import { rentalQuery, unitQuery } from "../api/rentals";
import { transitions } from "../domain/transitions";
import { RentalTransition } from "./rental-transitions";
import { useEquipmentPermissions } from "./use-permissions";
const route = getRouteApi("/app/equipment-3r/rental-cases/$caseId" as never);
export function RentalRecord() {
  const { caseId } = route.useParams() as { caseId: string };
  return <Case key={caseId} id={caseId} />;
}
function Case({ id }: { id: string }) {
  const query = useQuery(rentalQuery(id));
  const row = query.data;
  const { can, user } = useEquipmentPermissions();
  const unit = useQuery({ ...unitQuery(row?.unitId ?? ""), enabled: !!row && row.status === "CLOSED" });
  const available = row ? transitions(row, unit.data?.openDispositionId, user, can) : [];
  const [action, edit] = useState<(typeof available)[number]>();
  const [receipt, saved] = useState("");
  return (
    <DocumentDecision
      q={query}
      head={{ title: t("equipment.rental"), recordTitle: row?.customerName }}
      decisionLabel={t("equipment.actions")}
      notes={receipt && <Receipt state="recorded" message={receipt} />}
      document={
        row && (
          <>
            <KeyValue
              items={[
                { key: "status", label: t("equipment.status"), value: codeLabel(row.status) },
                { key: "site", label: t("equipment.field.siteReference"), value: row.siteReference },
                {
                  key: "monthly",
                  label: t("equipment.field.monthlyRateMinor"),
                  value: fmtKrw(String(row.monthlyRateMinor)),
                },
                { key: "term", label: t("equipment.field.durationMonths"), value: String(row.durationMonths) },
                { key: "created", label: t("equipment.created"), value: fmtDateTime(row.createdAt) },
                ...(row.approval
                  ? [
                      {
                        key: "approval",
                        label: t("equipment.command.approval"),
                        value: [row.approval.decision && codeLabel(row.approval.decision), row.approval.reason]
                          .filter(Boolean)
                          .join(" · "),
                      },
                    ]
                  : []),
                ...(row.dispatch
                  ? [
                      {
                        key: "dispatch",
                        label: t("equipment.command.dispatch"),
                        value: [row.dispatch.carrierName, row.dispatch.vehicleReference].join(" · "),
                      },
                    ]
                  : []),
                ...(row.handover
                  ? [
                      {
                        key: "handover",
                        label: t("equipment.command.handover"),
                        value: [
                          row.handover.recipientName,
                          row.handover.handedOverAt && fmtDateTime(row.handover.handedOverAt),
                          row.handover.evidenceObjectId,
                        ]
                          .filter(Boolean)
                          .join(" · "),
                      },
                    ]
                  : []),
                ...(row.returnedAt
                  ? [{ key: "returned", label: t("equipment.command.return"), value: fmtDateTime(row.returnedAt) }]
                  : []),
                ...(row.assessment
                  ? [
                      {
                        key: "assessment",
                        label: t("equipment.command.assessment"),
                        value: [
                          row.assessment.conditionGrade,
                          row.assessment.findings,
                          row.assessment.disposition && codeLabel(row.assessment.disposition),
                        ]
                          .filter(Boolean)
                          .join(" · "),
                      },
                    ]
                  : []),
              ]}
            />
            {row.inspections.length > 0 && (
              <ol>
                {row.inspections.map((r) => (
                  <li key={r.id}>
                    {fmtDateTime(r.inspectedAt)} · {codeLabel(r.outcome)} · {r.findings} {r.maintenanceNote}
                  </li>
                ))}
              </ol>
            )}
            {row.status === "CLOSED" && <QueryState q={unit}>{(u) => <p>{codeLabel(u.availability)}</p>}</QueryState>}
          </>
        )
      }
      decision={
        available.length > 0 && (
          <Toolbar>
            {available.map((c) => (
              <Button key={c} onClick={() => edit(c)}>
                {t(`equipment.command.${c}`)}
              </Button>
            ))}
          </Toolbar>
        )
      }
      overlays={
        row &&
        action &&
        available.includes(action) && (
          <RentalTransition
            key={action}
            command={action}
            row={row}
            close={() => edit(undefined)}
            done={() => {
              saved(t("equipment.recorded", { name: t(`equipment.command.${action}`) }));
              edit(undefined);
            }}
          />
        )
      }
    />
  );
}
